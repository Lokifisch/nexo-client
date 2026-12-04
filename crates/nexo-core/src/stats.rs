//! Play time: one JSON line per finished game session, kept in `sessions.jsonl`
//! under the data directory.
//!
//! Local only. Nothing here is sent anywhere, and nothing reads another
//! player's data: the file holds what this launcher started on this machine.
//! The record is append-only, so a crash can lose at most the session being
//! written, and a damaged line costs that line, not the history.

use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;

const DAY: u64 = 86_400;
/// How many days the bar chart covers, today included.
pub const DAYS: usize = 14;

/// One time a game was started and later ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub instance: String,
    /// The account's UUID, as the launcher knows it.
    pub account: String,
    /// Unix seconds when the game came up.
    pub start: u64,
    pub secs: u64,
}

/// Adds one line. A single `write_all` on an `O_APPEND` file, so two launchers
/// finishing at once can't interleave half-lines.
pub fn append(paths: &Paths, session: &Session) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(session)?;
    line.push(b'\n');
    std::fs::create_dir_all(paths.root())?;
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    // Owner-only like the other files here: it says when someone played.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(paths.stats_file())?.write_all(&line)
}

/// Every session on record, oldest first as written. Lines that don't read
/// (a hand edit, a torn last line) are skipped.
pub fn load(paths: &Paths) -> Vec<Session> {
    let Ok(text) = std::fs::read_to_string(paths.stats_file()) else { return Vec::new() };
    text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

/// A recorded game that ran longer than this is a stale marker, not a session.
const MAX_SESSION: u64 = 3 * DAY;

/// A name that becomes part of a file name here must not be able to leave the folder.
fn plain(name: &str) -> bool {
    !name.is_empty() && name != ".." && !name.contains(['/', '\\'])
}

fn open_file(paths: &Paths, instance: &str, account: &str) -> std::path::PathBuf {
    paths.stats_open_dir().join(format!("{}.json", crate::running::session_key(instance, account)))
}

/// Notes that a game is up (`secs` is 0, the session isn't over). The game is
/// not tied to the launcher and may outlive it, so this file is what lets the
/// next launcher start settle the session; see [`settle`].
pub fn begin(paths: &Paths, session: &Session) -> std::io::Result<()> {
    if !plain(&session.instance) || !plain(&session.account) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(paths.stats_open_dir())?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(open_file(paths, &session.instance, &session.account))?.write_all(&serde_json::to_vec(session)?)
}

/// The game ended while the launcher watched: record it (a zero-second one is
/// not a session) and drop its marker. Appended first, so a crash in between
/// double-counts one session rather than losing it.
pub fn finish(paths: &Paths, session: &Session) -> std::io::Result<()> {
    if session.secs > 0 {
        append(paths, session)?;
    }
    let _ = std::fs::remove_file(open_file(paths, &session.instance, &session.account));
    Ok(())
}

/// Records the sessions whose game outlived the launcher that started them,
/// and returns how many it recorded. Run once at start-up, before any launch.
///
/// A marker whose instance `running` still reports is left for a later start.
/// Otherwise the game's end is taken from its `latest.log` (the last thing it
/// wrote), no later than `now`; a marker with no log, a log older than the
/// start, or a span past [`MAX_SESSION`] is dropped without a session.
// ponytail: the end is the log's last write, so a game left idle in a menu for a
// while loses that tail; a game still running at this start is settled at the next.
pub fn settle(paths: &Paths, now: u64, running: impl Fn(&str) -> bool) -> usize {
    let Ok(dir) = std::fs::read_dir(paths.stats_open_dir()) else { return 0 };
    let mut settled = 0;
    for entry in dir.flatten() {
        let marker = entry.path();
        let open = std::fs::read_to_string(&marker)
            .ok()
            .and_then(|text| serde_json::from_str::<Session>(&text).ok())
            .filter(|s| plain(&s.instance) && plain(&s.account));
        let Some(open) = open else {
            let _ = std::fs::remove_file(&marker);
            continue;
        };
        if running(&open.instance) {
            continue;
        }
        let end = std::fs::metadata(paths.instance(&open.instance).join("logs").join("latest.log"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs())
            .min(now);
        let secs = end.saturating_sub(open.start);
        if (1..=MAX_SESSION).contains(&secs) {
            if append(paths, &Session { secs, ..open }).is_err() {
                continue; // keep the marker; the next start tries again
            }
            settled += 1;
        }
        let _ = std::fs::remove_file(&marker);
    }
    settled
}

/// [`settle`] with the real clock and the real process list.
pub fn settle_now(paths: &Paths) -> usize {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    settle(paths, now, |instance| game_running(paths, instance))
}

/// Whether a Java process is running in this instance's folder, which is where
/// the launcher starts every game. A recorded pid would be sturdier on paper,
/// but a pid can be reused by an unrelated process; the folder can't.
pub fn game_running(paths: &Paths, instance: &str) -> bool {
    let dir = paths.instance(instance);
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_cwd(sysinfo::UpdateKind::Always),
    );
    system
        .processes()
        .values()
        .filter(|p| p.name().to_string_lossy().to_ascii_lowercase().contains("java"))
        // Both sides canonical: on Windows `canonicalize` gives `\\?\C:\…` and sysinfo's cwd is `C:\…`.
        .any(|p| p.cwd().and_then(|cwd| std::fs::canonicalize(cwd).ok()).as_deref() == Some(dir.as_path()))
}

/// What the Stats screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub total_secs: u64,
    pub sessions: usize,
    /// Longest first; ties by name so the order doesn't flicker.
    pub per_instance: Vec<(String, u64)>,
    /// Seconds played per day, oldest first, ending with the day of `now`.
    pub days: [u64; DAYS],
}

impl Summary {
    pub fn average_secs(&self) -> u64 {
        self.total_secs.checked_div(self.sessions as u64).unwrap_or(0)
    }
}

/// `names` turns an instance id into what to show; an id with no entry (an
/// instance since deleted) is shown as it is.
// ponytail: days are UTC days, not local ones (no time-zone crate here); a late
// evening session can land on the next bar for someone west of Greenwich.
pub fn summarize(sessions: &[Session], now: u64, names: &HashMap<String, String>) -> Summary {
    let mut summary = Summary::default();
    let mut per: HashMap<&str, u64> = HashMap::new();
    let today = now / DAY;
    for session in sessions {
        summary.total_secs = summary.total_secs.saturating_add(session.secs);
        summary.sessions += 1;
        *per.entry(&session.instance).or_default() += session.secs;
        let ago = today.saturating_sub(session.start / DAY);
        // A clock set back puts a session in the future: counted in the totals, but no bar.
        if session.start / DAY <= today && (ago as usize) < DAYS {
            summary.days[DAYS - 1 - ago as usize] += session.secs;
        }
    }
    let mut per_instance: Vec<(String, u64)> =
        per.into_iter().map(|(id, secs)| (names.get(id).cloned().unwrap_or_else(|| id.to_string()), secs)).collect();
    per_instance.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    summary.per_instance = per_instance;
    summary
}

/// "3h 20m", "45m", "30s": the shortest honest spelling.
pub fn format_duration(secs: u64) -> String {
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s => match (s / 3600, s % 3600 / 60) {
            (h, 0) => format!("{h}h"),
            (h, m) => format!("{h}h {m}m"),
        },
    }
}

/// "Sat 28 Nov" for the UTC day `days` after 1970-01-01.
pub fn day_label(days: u64) -> String {
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // Days to a calendar date, in the shape of the usual civil-from-days
    // derivation: shift the year to start in March so the leap day is last.
    let z = days as i64 + 719_468;
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    format!("{} {day} {}", WEEKDAYS[(days % 7) as usize], MONTHS[(month - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> Paths {
        Paths::with_root(std::env::temp_dir().join(format!("nexo-stats-{}", uuid::Uuid::new_v4())))
    }

    fn session(instance: &str, start: u64, secs: u64) -> Session {
        Session { instance: instance.into(), account: "a".into(), start, secs }
    }

    #[test]
    fn reads_what_it_appends() {
        let paths = scratch();
        assert!(load(&paths).is_empty(), "no file is no history");
        let one = session("fabric", 1_000, 90);
        let two = session("pvp", 2_000, 3_600);
        append(&paths, &one).unwrap();
        append(&paths, &two).unwrap();
        assert_eq!(load(&paths), vec![one, two]);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn a_damaged_line_costs_only_itself() {
        let paths = scratch();
        append(&paths, &session("a", 1, 10)).unwrap();
        let mut file = std::fs::OpenOptions::new().append(true).open(paths.stats_file()).unwrap();
        file.write_all(b"{not json\n{\"instance\":\"b\",\"acc").unwrap();
        // A torn last line, then a later good append glued to it, is still only one lost line.
        file.write_all(b"\n").unwrap();
        append(&paths, &session("c", 2, 20)).unwrap();
        let ids: Vec<_> = load(&paths).into_iter().map(|s| s.instance).collect();
        assert_eq!(ids, ["a", "c"]);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    /// A log whose last write was `at` seconds after the epoch.
    fn log_written_at(paths: &Paths, instance: &str, at: u64) {
        let dir = paths.instance(instance).join("logs");
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join("latest.log")).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at)).unwrap();
    }

    fn markers(paths: &Paths) -> usize {
        std::fs::read_dir(paths.stats_open_dir()).map_or(0, |d| d.count())
    }

    #[test]
    fn a_game_that_outlived_the_launcher_is_settled_from_its_log() {
        let paths = scratch();
        begin(&paths, &session("fabric", 1_000, 0)).unwrap();
        log_written_at(&paths, "fabric", 1_900);
        assert_eq!(settle(&paths, 5_000, |_| false), 1);
        assert_eq!(load(&paths), vec![session("fabric", 1_000, 900)]);
        assert_eq!(markers(&paths), 0, "settled once");
        assert_eq!(settle(&paths, 5_000, |_| false), 0);
        assert_eq!(load(&paths).len(), 1);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn a_game_still_running_is_left_for_later() {
        let paths = scratch();
        begin(&paths, &session("fabric", 1_000, 0)).unwrap();
        log_written_at(&paths, "fabric", 1_900);
        assert_eq!(settle(&paths, 5_000, |id| id == "fabric"), 0);
        assert!(load(&paths).is_empty());
        assert_eq!(markers(&paths), 1, "kept");
        assert_eq!(settle(&paths, 5_000, |_| false), 1, "and recorded once it has ended");
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn implausible_leftovers_are_dropped_not_recorded() {
        let paths = scratch();
        // The log never got written after the start (a crash on boot).
        begin(&paths, &session("early", 1_000, 0)).unwrap();
        log_written_at(&paths, "early", 400);
        // No log at all (the instance was deleted).
        begin(&paths, &session("gone", 1_000, 0)).unwrap();
        // A log from long after: some later run touched it.
        begin(&paths, &session("late", 1_000, 0)).unwrap();
        log_written_at(&paths, "late", 1_000 + MAX_SESSION + 1);
        // A damaged marker, and one naming a path outside the folder.
        std::fs::write(paths.stats_open_dir().join("junk.json"), b"{nope").unwrap();
        std::fs::write(
            paths.stats_open_dir().join("evil.json"),
            br#"{"instance":"../x","account":"a","start":1,"secs":0}"#,
        )
        .unwrap();
        assert_eq!(settle(&paths, 10_000_000, |_| false), 0);
        assert!(load(&paths).is_empty());
        assert_eq!(markers(&paths), 0);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn a_new_launch_after_a_leftover_keeps_both_sessions() {
        let paths = scratch();
        // Earlier launcher closed first; the game ended at 1_900 by its log.
        begin(&paths, &session("fabric", 1_000, 0)).unwrap();
        log_written_at(&paths, "fabric", 1_900);
        // The next launch settles before it starts the game (which rewrites the log)...
        assert_eq!(settle(&paths, 5_000, |_| false), 1);
        log_written_at(&paths, "fabric", 4_900);
        // ...then notes and finishes its own session, with the same account.
        begin(&paths, &session("fabric", 4_000, 0)).unwrap();
        finish(&paths, &session("fabric", 4_000, 800)).unwrap();
        assert_eq!(load(&paths), vec![session("fabric", 1_000, 900), session("fabric", 4_000, 800)]);
        assert_eq!(markers(&paths), 0);
        assert!(!game_running(&paths, "fabric"), "no Java process runs in a folder that doesn't exist");
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn the_end_is_never_later_than_now() {
        let paths = scratch();
        begin(&paths, &session("fabric", 1_000, 0)).unwrap();
        log_written_at(&paths, "fabric", 9_000); // a clock that ran ahead
        assert_eq!(settle(&paths, 1_600, |_| false), 1);
        assert_eq!(load(&paths)[0].secs, 600);
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn finishing_records_once_and_clears_the_marker() {
        let paths = scratch();
        begin(&paths, &session("fabric", 1_000, 0)).unwrap();
        assert_eq!(markers(&paths), 1);
        finish(&paths, &session("fabric", 1_000, 120)).unwrap();
        assert_eq!(markers(&paths), 0);
        assert_eq!(load(&paths), vec![session("fabric", 1_000, 120)]);
        assert!(begin(&paths, &session("../x", 1, 0)).is_err(), "no marker outside the folder");
        let _ = std::fs::remove_dir_all(paths.root());
    }

    #[test]
    fn adds_up() {
        let now = 100 * DAY + 5;
        let names = HashMap::from([("fabric".to_string(), "Fabric 26.3".to_string())]);
        let sessions = [
            session("fabric", now, 3_600),
            session("fabric", now - DAY, 1_800),
            session("gone", now - 3 * DAY, 600),
            // Exactly DAYS days back falls off the chart but stays in the totals.
            session("gone", now - DAYS as u64 * DAY, 60),
            // From a clock that was ahead: totals only.
            session("fabric", now + 2 * DAY, 100),
        ];
        let s = summarize(&sessions, now, &names);
        assert_eq!((s.total_secs, s.sessions), (6_160, 5));
        assert_eq!(s.average_secs(), 1_232);
        assert_eq!(s.per_instance, [("Fabric 26.3".to_string(), 5_500), ("gone".to_string(), 660)]);
        assert_eq!(s.days[DAYS - 1], 3_600);
        assert_eq!(s.days[DAYS - 2], 1_800);
        assert_eq!(s.days[DAYS - 4], 600);
        assert_eq!(s.days.iter().sum::<u64>(), 6_000);
        assert_eq!(summarize(&[], now, &names).average_secs(), 0, "no sessions, no division by zero");
    }

    #[test]
    fn day_labels() {
        assert_eq!(day_label(0), "Thu 1 Jan");
        assert_eq!(day_label(11_016), "Tue 29 Feb", "leap day of 2000");
        assert_eq!(day_label(20_785), "Sat 28 Nov", "the date this was written");
        assert_eq!(day_label(19_723), "Mon 1 Jan", "2024");
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(30), "30s");
        assert_eq!(format_duration(45 * 60), "45m");
        assert_eq!(format_duration(2 * 3600), "2h");
        assert_eq!(format_duration(3 * 3600 + 20 * 60 + 9), "3h 20m");
    }
}
