//! Running the game inside an operating-system sandbox.
//!
//! A hostile mod runs with everything the player's account can do: it can read browser and Discord
//! data, SSH keys, and reach services on this computer. In a sandbox the game sees only what it needs
//! (its own instance folder, the libraries, the Java runtime) plus whatever the player allows here.
//!
//! The mechanism is the vendored `modrinth-sandbox` crate (Bubblewrap on Linux; see
//! `crates/modrinth-sandbox/README.md`). Linux only for now. Without that crate's Java agent the game
//! still holds the real access token, so a hostile mod with **network** access could use the player's
//! login; turning the network off closes that. The policy below is what the settings screen edits.
//!
//! What is pure (policy, folder resolution, splitting the launch command) lives here without the crate
//! so it can be tested offline; only [`spawn`] touches it.

pub mod net;
pub use net::NetworkMode;

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// How much of a folder the game may use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    #[default]
    None,
    Read,
    ReadWrite,
}

impl Access {
    pub const ALL: [Access; 3] = [Access::None, Access::Read, Access::ReadWrite];

    pub fn label(self) -> &'static str {
        match self {
            Access::None => "No access",
            Access::Read => "Read only",
            Access::ReadWrite => "Read and write",
        }
    }
}

impl std::fmt::Display for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// A folder the player chose to share with the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxFolder {
    pub path: PathBuf,
    /// `false` is read only.
    #[serde(default)]
    pub write: bool,
}

/// What a sandboxed game may reach beyond its own instance folder. The same shape is used for the
/// launcher-wide default and for an instance that overrides it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxPolicy {
    /// Internet **and** this computer's own `localhost` services. Off also stops multiplayer and
    /// anything a mod downloads. With the network on, the game can reach services on this computer too:
    /// the sandbox cannot tell the two apart.
    pub network: NetworkMode,
    pub documents: Access,
    pub downloads: Access,
    /// Extra folders, each read only or read and write.
    pub folders: Vec<SandboxFolder>,
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        // Network on, like Modrinth's: servers are the main thing people launch a game for.
        Self { network: NetworkMode::Open, documents: Access::None, downloads: Access::None, folders: Vec::new() }
    }
}

/// Host paths to hand to the sandbox, resolved from a policy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exposed {
    pub read_only: Vec<PathBuf>,
    pub read_write: Vec<PathBuf>,
}

/// True for a folder that would hand over far more than the player means: the filesystem root, the home
/// folder itself, or anything that contains it. Refused when added and again when resolved, because
/// `settings.json` can be edited by hand.
pub fn is_too_broad(path: &Path, home: Option<&Path>) -> bool {
    const SYSTEM: [&str; 9] = ["/etc", "/run", "/var", "/dev", "/sys", "/proc", "/boot", "/root", "/usr"];
    path.parent().is_none()
        || home.is_some_and(|home| home.starts_with(path))
        || SYSTEM.iter().any(|root| path.starts_with(root))
}

/// True if `path` is, contains or sits inside one of `protected` (the launcher's own data: account files, instances).
fn touches(path: &Path, protected: &[PathBuf]) -> bool {
    protected.iter().any(|p| p.starts_with(path) || path.starts_with(p))
}

/// The folders that must never be shared: the launcher's data and the mod's shared store.
pub fn protected_paths(paths: &crate::paths::Paths) -> Vec<PathBuf> {
    let root = paths.root().to_path_buf();
    vec![std::fs::canonicalize(&root).unwrap_or(root)]
}

/// Turns a policy into the host paths to expose. Pure: it does not check that anything exists.
pub fn exposed_paths(
    policy: &SandboxPolicy,
    documents: Option<&Path>,
    downloads: Option<&Path>,
    home: Option<&Path>,
    protected: &[PathBuf],
) -> Exposed {
    let mut out = Exposed::default();
    // Symlinks and `..` are resolved first: a link to the home folder must not pass a check on its name.
    let home = home.map(|h| std::fs::canonicalize(h).unwrap_or_else(|_| h.to_path_buf()));
    let resolve = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let refused = |p: &Path| is_too_broad(p, home.as_deref()) || touches(p, protected);
    for (dir, access) in [(documents, policy.documents), (downloads, policy.downloads)] {
        let Some(dir) = dir else { continue };
        let dir = &resolve(dir);
        // `XDG_DOCUMENTS_DIR=$HOME` is how people switch the folder off; it must not hand over everything.
        if refused(dir) {
            continue;
        }
        match access {
            Access::None => {}
            Access::Read => out.read_only.push(dir.to_path_buf()),
            Access::ReadWrite => out.read_write.push(dir.to_path_buf()),
        }
    }
    for folder in &policy.folders {
        if !folder.path.is_absolute() {
            continue;
        }
        let path = resolve(&folder.path);
        if refused(&path) {
            continue;
        }
        if folder.write {
            out.read_write.push(path);
        } else {
            out.read_only.push(path);
        }
    }
    // A folder listed twice, or inside one that is already shared, would only repeat itself.
    for list in [&mut out.read_only, &mut out.read_write] {
        list.sort();
        list.dedup();
    }
    out
}

/// The player's Documents and Downloads folders, as the desktop names them.
pub fn user_folders() -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    let dirs = directories::UserDirs::new();
    (
        dirs.as_ref().and_then(|d| d.document_dir().map(Path::to_path_buf)),
        dirs.as_ref().and_then(|d| d.download_dir().map(Path::to_path_buf)),
        dirs.as_ref().map(|d| d.home_dir().to_path_buf()),
    )
}

/// A launch command taken apart into the pieces the sandbox crate wants separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitCommand {
    /// JVM options that carry no host path the sandbox has to rewrite.
    pub jvm_args: Vec<OsString>,
    pub classpath: Vec<PathBuf>,
    /// `-Djava.library.path`.
    pub natives: PathBuf,
    /// Everything after the main class.
    pub main_args: Vec<OsString>,
}

/// Splits `java`'s arguments (without the program) at the main class. `generated` lists the options the
/// sandbox crate builds itself (`-cp`, `-Djava.library.path`, ...); those are dropped here so they aren't
/// given twice.
pub fn split_command(args: &[OsString], main_class: &str, generated: &[&str]) -> Result<SplitCommand> {
    let main_index = args
        .iter()
        .position(|a| a.to_string_lossy() == main_class)
        .ok_or_else(|| Error::invalid("the game's launch command has no main class"))?;
    let mut classpath = Vec::new();
    let mut natives = None;
    let mut jvm_args = Vec::new();
    let mut i = 0;
    while i < main_index {
        let arg = args[i].to_string_lossy().into_owned();
        if arg == "-cp" || arg == "-classpath" {
            if let Some(value) = args.get(i + 1) {
                classpath = std::env::split_paths(value).collect();
            }
            i += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("-Djava.library.path=") {
            natives = Some(PathBuf::from(value));
            i += 1;
            continue;
        }
        let is_generated = generated
            .iter()
            .any(|name| arg == *name || arg.starts_with(&format!("{name}=")) || arg.starts_with(&format!("{name}:")));
        if !is_generated {
            jvm_args.push(args[i].clone());
        }
        i += 1;
    }
    Ok(SplitCommand {
        jvm_args,
        classpath,
        natives: natives.ok_or_else(|| Error::invalid("the game's launch command has no native library path"))?,
        main_args: args[main_index + 1..].to_vec(),
    })
}

/// Why sandboxing can't be used here, or `Ok` when it can. Cheap: only looks for the helper programs.
pub fn available() -> std::result::Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let on_path = |name: &str| {
            std::env::var_os("PATH")
                .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
        };
        if !on_path("bwrap") {
            return Err("Bubblewrap isn't installed. Install the `bubblewrap` package to use the sandbox.".into());
        }
        if !on_path("xdg-dbus-proxy") {
            return Err("xdg-dbus-proxy isn't installed. Install the `xdg-dbus-proxy` package to use the sandbox.".into());
        }
        if !Path::new("/dev/fuse").exists() {
            return Err("FUSE isn't available on this system (/dev/fuse is missing).".into());
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("The sandbox only works on Linux so far.".into())
    }
}

/// Why the Approve network mode can't be used here (needs `ip` and `nft` from the system).
pub fn approve_available() -> std::result::Result<(), String> {
    for tool in ["ip", "nft"] {
        let found = ["/usr/bin", "/usr/sbin", "/bin", "/sbin"].iter().any(|d| Path::new(d).join(tool).is_file());
        if !found {
            return Err(format!("Approve needs `{tool}` installed (the `iproute2` and `nftables` packages)."));
        }
    }
    Ok(())
}

/// The sandbox may relaunch this program as a helper; call this first thing in `main` and return when it
/// says `true`.
pub fn run_helper() -> bool {
    #[cfg(target_os = "linux")]
    {
        modrinth_sandbox::helper::run_default().unwrap_or_else(|err| {
            tracing::warn!(%err, "sandbox helper failed");
            false
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Starts the game inside the sandbox. `command` is the ordinary launch command (what
/// `Launcher::build_command` returns); `java` is the JVM it runs.
#[cfg(target_os = "linux")]
pub async fn spawn(
    paths: &crate::paths::Paths,
    instance_id: &str,
    instance_name: &str,
    command: &tokio::process::Command,
    main_class: &str,
    java: &Path,
    policy: &SandboxPolicy,
) -> Result<crate::running::GameProcess> {
    use modrinth_sandbox::minecraft::{self, MinecraftCommand};
    use modrinth_sandbox::{SandboxArg, SandboxEnv};

    let args: Vec<OsString> = command.as_std().get_args().map(OsString::from).collect();
    let split = split_command(&args, main_class, minecraft::JVM_ARGUMENTS)?;

    let work = paths.sandbox();
    let (persist, launcher_files) = (work.join("persist"), work.join("launcher"));
    for dir in [&persist, &launcher_files] {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io { path: dir.clone(), source })?;
    }
    let jre = std::fs::canonicalize(java)
        .ok()
        .and_then(|real| real.parent().and_then(Path::parent).map(Path::to_path_buf))
        .ok_or_else(|| Error::invalid(format!("{} isn't inside a Java runtime", java.display())))?;

    // A runtime that isn't in its own folder (`/usr/local/bin/java`) would expose the parent of `bin`.
    if jre.components().count() < 3 || is_too_broad(&jre, user_folders().2.as_deref()) && !jre.starts_with("/usr") {
        return Err(Error::invalid(format!("Java at {} isn't inside its own runtime folder, so the sandbox won't share it.", jre.display())));
    }
    let (documents, downloads, home) = user_folders();
    let mut exposed = exposed_paths(policy, documents.as_deref(), downloads.as_deref(), home.as_deref(), &protected_paths(paths));
    // The sandbox refuses a path that doesn't exist, and a folder on an unplugged drive shouldn't stop the game.
    exposed.read_only.retain(|p| p.exists());
    exposed.read_write.retain(|p| p.exists());

    let mut mc = MinecraftCommand::default();
    mc.jre_path = jre;
    mc.classpath = split.classpath;
    mc.natives_path = split.natives;
    mc.assets_path = paths.assets();
    mc.instance_path = paths.instance(instance_id);
    mc.persistent_dir = Some(persist);
    mc.launcher_files_dir = Some(launcher_files);
    mc.read_only_paths = exposed.read_only;
    mc.read_write_paths = exposed.read_write;
    mc.allow_network = policy.network == NetworkMode::Open;
    mc.jvm_args = split.jvm_args.into_iter().map(SandboxArg::from).collect();
    mc.main_class = OsString::from(main_class).into();
    mc.main_class_args = split.main_args.into_iter().map(SandboxArg::from).collect();
    // Nexo Mod reads this to leave the OS keychain and the launcher's shared files alone.
    mc.extra_environment.insert("NEXO_SANDBOXED".into(), "1".into());

    let sandboxed = minecraft::setup_minecraft_command(mc)
        .await
        .map_err(|err| Error::invalid(format!("could not set up the sandbox: {err:#}")))?;
    let mut sandboxed = sandboxed;
    if policy.network == NetworkMode::Approve {
        approve_available().map_err(Error::invalid)?;
        // The game gets an empty network of its own; `nexo --nexo-netwrap` inside redirects everything to the broker.
        let broker = net::Broker::start(paths, instance_id, instance_name)?;
        let me = std::env::current_exe().map_err(|source| Error::Io { path: "current exe".into(), source })?;
        sandboxed.read_write_paths.push(broker.dir().to_path_buf());
        sandboxed.extra_bwrap_args = ["--uid", "0", "--gid", "0", "--cap-add", "CAP_NET_ADMIN", "--cap-add", "CAP_SETPCAP"].iter().map(OsString::from).collect();
        // This program becomes the sandbox's executable and starts Java itself once the jail is up.
        let java = std::mem::replace(&mut sandboxed.executable, me);
        let mut args = vec!["--nexo-netwrap".into(), broker.socket().into(), java.into(), "-Djava.net.preferIPv4Stack=true".into()];
        args.append(&mut sandboxed.args);
        sandboxed.args = args;
        sandboxed.on_finish.push(Box::new(move || drop(broker)));
    }
    let env = SandboxEnv::new()
        .await
        .map_err(|err| Error::invalid(format!("could not start the sandbox: {err:#}")))?;
    let child = env
        .spawn(sandboxed)
        .await
        .map_err(|err| Error::invalid(format!("could not start the game in the sandbox: {err:#}")))?;
    Ok(crate::running::GameProcess::Sandboxed(Box::new(child)))
}

#[cfg(not(target_os = "linux"))]
pub async fn spawn(
    _paths: &crate::paths::Paths,
    _instance_id: &str,
    _instance_name: &str,
    _command: &tokio::process::Command,
    _main_class: &str,
    _java: &Path,
    _policy: &SandboxPolicy,
) -> Result<crate::running::GameProcess> {
    Err(Error::invalid("The sandbox only works on Linux so far."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn defaults_keep_the_network_and_hide_the_user_folders() {
        let policy = SandboxPolicy::default();
        assert_eq!(policy.network, NetworkMode::Open);
        assert_eq!((policy.documents, policy.downloads), (Access::None, Access::None));
        assert!(policy.folders.is_empty());
        assert_eq!(exposed_paths(&policy, Some(Path::new("/h/Documents")), Some(Path::new("/h/Downloads")), None, &[]), Exposed::default());
    }

    #[cfg(unix)]
    #[test]
    fn documents_downloads_and_custom_folders_are_resolved_by_access() {
        let policy = SandboxPolicy {
            network: NetworkMode::Closed,
            documents: Access::Read,
            downloads: Access::ReadWrite,
            folders: vec![
                SandboxFolder { path: "/data/schematics".into(), write: true },
                SandboxFolder { path: "/data/packs".into(), write: false },
                SandboxFolder { path: "/data/packs".into(), write: false },
            ],
        };
        let out = exposed_paths(&policy, Some(Path::new("/h/Documents")), Some(Path::new("/h/Downloads")), Some(Path::new("/h")), &[]);
        assert_eq!(out.read_only, [PathBuf::from("/data/packs"), PathBuf::from("/h/Documents")]);
        assert_eq!(out.read_write, [PathBuf::from("/data/schematics"), PathBuf::from("/h/Downloads")]);
        // A desktop with no Documents folder just has nothing to share.
        assert_eq!(exposed_paths(&policy, None, None, None, &[]).read_only, [PathBuf::from("/data/packs")]);
    }

    #[cfg(unix)]
    #[test]
    fn folders_that_would_expose_too_much_are_dropped() {
        let home = Path::new("/home/me");
        assert!(is_too_broad(Path::new("/"), Some(home)));
        assert!(is_too_broad(Path::new("/home"), Some(home)));
        assert!(is_too_broad(Path::new("/home/me"), Some(home)));
        assert!(!is_too_broad(Path::new("/home/me/Games"), Some(home)));
        assert!(!is_too_broad(Path::new("/mnt/data"), Some(home)));
        let policy = SandboxPolicy {
            folders: ["/", "/home", "/home/me", "relative/dir", "/home/me/Games"]
                .map(|p| SandboxFolder { path: p.into(), write: true })
                .to_vec(),
            ..Default::default()
        };
        assert_eq!(exposed_paths(&policy, None, None, Some(home), &[]).read_write, [PathBuf::from("/home/me/Games")]);
    }

    #[test]
    fn the_launcher_data_system_roots_and_a_home_documents_folder_are_refused() {
        let home = Path::new("/home/me");
        let data = vec![PathBuf::from("/home/me/.local/share/nexo")];
        let policy = SandboxPolicy {
            documents: Access::ReadWrite,
            folders: ["/home/me/.local/share", "/home/me/.local/share/nexo/instances", "/etc", "/run/user/1000"]
                .map(|p| SandboxFolder { path: p.into(), write: true })
                .to_vec(),
            ..Default::default()
        };
        // Documents set to the home folder shares nothing.
        assert_eq!(exposed_paths(&policy, Some(home), None, Some(home), &data), Exposed::default());
    }

    #[test]
    fn a_policy_survives_json_and_an_old_file_gets_the_defaults() {
        let policy = SandboxPolicy {
            network: NetworkMode::Closed,
            documents: Access::Read,
            downloads: Access::None,
            folders: vec![SandboxFolder { path: "/x".into(), write: true }],
        };
        let json = serde_json::to_string(&policy).unwrap();
        assert!(json.contains(r#""documents":"read""#), "{json}");
        assert_eq!(serde_json::from_str::<SandboxPolicy>(&json).unwrap(), policy);
        assert_eq!(serde_json::from_str::<SandboxPolicy>("{}").unwrap(), SandboxPolicy::default());
        assert_eq!(serde_json::from_str::<SandboxPolicy>(r#"{"network":false}"#).unwrap().documents, Access::None);
        let folder: SandboxFolder = serde_json::from_str(r#"{"path":"/y"}"#).unwrap();
        assert!(!folder.write, "read only unless it says otherwise");
    }

    #[cfg(unix)]
    #[test]
    fn the_launch_command_is_split_at_the_main_class() {
        let args = os(&[
            "-Xmx4096M",
            "-Djava.library.path=/data/natives",
            "-Dminecraft.launcher.brand=nexo",
            "-Dio.netty.native.workdir=/ignored",
            "-cp",
            "/lib/a.jar:/lib/b.jar",
            "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "--username",
            "Steve",
        ]);
        let split = split_command(&args, "net.fabricmc.loader.impl.launch.knot.KnotClient", &["-Dio.netty.native.workdir", "-cp"]).unwrap();
        assert_eq!(split.jvm_args, os(&["-Xmx4096M", "-Dminecraft.launcher.brand=nexo"]));
        assert_eq!(split.classpath, [PathBuf::from("/lib/a.jar"), PathBuf::from("/lib/b.jar")]);
        assert_eq!(split.natives, PathBuf::from("/data/natives"));
        assert_eq!(split.main_args, os(&["--username", "Steve"]));
    }

    #[test]
    fn a_command_missing_its_main_class_or_natives_is_refused() {
        assert!(split_command(&os(&["-cp", "/a", "Main"]), "Other", &[]).is_err());
        let err = split_command(&os(&["-cp", "/a", "Main"]), "Main", &[]).unwrap_err().to_string();
        assert!(err.contains("native"), "{err}");
    }
}
