//! Network rules for the sandbox: Open / Approve / Closed.
//!
//! **Approve** works without touching the host network. The game runs in its own empty network
//! namespace; a small wrapper (`nexo --nexo-netwrap`, started *inside* the sandbox by bwrap with
//! `CAP_NET_ADMIN`) redirects every outgoing TCP connection to a local proxy, answers DNS itself
//! with made-up addresses (so a name never leaves the machine before it is approved), drops all
//! privileges, then starts the game. The proxy forwards each connection over a unix socket to the
//! [`Broker`] in the launcher, which asks the user and only then dials the real network.
//! The broker treats every request as untrusted: it dials exactly the host and port it asked about.

use crate::error::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::PathBuf;

/// How much of the network the game gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworkMode {
    /// Everything, including this computer's own `localhost` services.
    #[default]
    Open,
    /// Each new destination asks first (TCP only; Linux only).
    Approve,
    /// Nothing.
    Closed,
}

impl NetworkMode {
    pub const ALL: [NetworkMode; 3] = [NetworkMode::Open, NetworkMode::Approve, NetworkMode::Closed];
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Approve => "Approve",
            Self::Closed => "Closed",
        }
    }
}

impl Serialize for NetworkMode {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            Self::Open => "open",
            Self::Approve => "approve",
            Self::Closed => "closed",
        })
    }
}

/// Accepts the old `true` / `false` as well as the three names.
impl<'de> Deserialize<'de> for NetworkMode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Bool(bool),
            Name(String),
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Bool(true) => Self::Open,
            Raw::Bool(false) => Self::Closed,
            Raw::Name(n) => match n.as_str() {
                "approve" => Self::Approve,
                "closed" => Self::Closed,
                _ => Self::Open,
            },
        })
    }
}

// ---------------------------------------------------------------- remembered answers

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub instance: String,
    /// A host name or an IP, lower case. `*.example.com` covers every subdomain.
    pub host: String,
    /// 0 = any port.
    #[serde(default)]
    pub port: u16,
}

#[derive(Default, Serialize, Deserialize)]
struct RuleFile {
    allow: Vec<Rule>,
}

fn rules_path(paths: &crate::paths::Paths) -> PathBuf {
    paths.sandbox().join("net-rules.json")
}

/// Destinations the user chose "Always" for.
pub fn list_rules(paths: &crate::paths::Paths) -> Vec<Rule> {
    std::fs::read(rules_path(paths))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<RuleFile>(&bytes).ok())
        .map(|f| f.allow)
        .unwrap_or_default()
}

fn save_rules(paths: &crate::paths::Paths, allow: Vec<Rule>) -> Result<()> {
    let path = rules_path(paths);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io { path: dir.to_path_buf(), source })?;
    }
    let json = serde_json::to_vec_pretty(&RuleFile { allow }).map_err(|e| Error::invalid(e.to_string()))?;
    std::fs::write(&path, json).map_err(|source| Error::Io { path, source })
}

pub fn add_rule(paths: &crate::paths::Paths, rule: Rule) -> Result<()> {
    let mut all = list_rules(paths);
    if !all.contains(&rule) {
        all.push(rule);
    }
    save_rules(paths, all)
}

pub fn remove_rule(paths: &crate::paths::Paths, rule: &Rule) -> Result<()> {
    let all = list_rules(paths).into_iter().filter(|r| r != rule).collect();
    save_rules(paths, all)
}

/// Does a remembered rule cover `host`?
pub fn rule_matches(rules: &[Rule], instance: &str, host: &str, port: u16) -> bool {
    rules.iter().filter(|r| r.instance == instance && (r.port == 0 || r.port == port)).any(|r| match r.host.strip_prefix("*.") {
        Some(suffix) => host.len() > suffix.len() + 1 && host.ends_with(suffix) && host.as_bytes()[host.len() - suffix.len() - 1] == b'.',
        None => r.host == host,
    })
}

// ---------------------------------------------------------------- request checking

/// A destination as a mod asked for it. Only plain host names and IPv4 literals pass.
pub fn valid_host(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

/// Addresses the broker never dials for the game: this computer and link-local (cloud metadata) always; for a
/// *name* also the private and reserved ranges, so an approved name can't be pointed at the router or the LAN.
/// A private address typed in as an IP literal goes through (a LAN server), because the prompt showed it.
pub fn forbidden_addr(ip: &std::net::IpAddr, literal: bool) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => {
            let o = v.octets();
            v.is_loopback() || v.is_unspecified() || v.is_link_local() || v.is_multicast() || v.is_broadcast() || o[0] == 0 || o[0] >= 240
                || (!literal && (v.is_private() || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0)))
        }
        // Native IPv6 never works here (the game only sees IPv4); mapped addresses follow the IPv4 rules.
        std::net::IpAddr::V6(v) => v.to_ipv4_mapped().is_none_or(|m| forbidden_addr(&m.into(), literal)),
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
use super::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
// ---------------------------------------------------------------- the broker (launcher side)

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Allow,
    Always,
    Deny,
}

struct Shared {
    paths: crate::paths::Paths,
    instance_id: String,
    name: String,
    session: Mutex<HashMap<String, (bool, Instant)>>,
    /// One question at a time; everything else waits and then finds the answer already cached.
    prompt: tokio::sync::Mutex<()>,
    /// Prompts nobody answered, in a row. Two in a row means nobody is there: stop asking and say no,
    /// or the game would sit through a timeout for every address it touches.
    locked_until: Mutex<Option<Instant>>,
    /// Caps live connections so a mod can't use up the launcher's file descriptors.
    slots: Arc<tokio::sync::Semaphore>,
}

/// Lives as long as the game: dropping it closes the socket and stops answering.
pub struct Broker {
    task: tokio::task::JoinHandle<()>,
    dir: PathBuf,
}

impl Drop for Broker {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Broker {
    /// The folder holding the socket, which the sandbox must be given read-write.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn socket(&self) -> PathBuf {
        self.dir.join("broker.sock")
    }

    pub fn start(paths: &crate::paths::Paths, instance_id: &str, name: &str) -> Result<Broker> {
        let mut tag = [0u8; 6];
        getrandom::fill(&mut tag).map_err(|e| Error::invalid(e.to_string()))?;
        let dir = paths.sandbox().join("net").join(hex::encode(tag));
        std::fs::create_dir_all(&dir).map_err(|source| Error::Io { path: dir.clone(), source })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        let listener = tokio::net::UnixListener::bind(dir.join("broker.sock")).map_err(|source| Error::Io { path: dir.clone(), source })?;
        let shared = Arc::new(Shared {
            paths: paths.clone(),
            instance_id: instance_id.to_owned(),
            name: name.to_owned(),
            session: Mutex::new(HashMap::new()),
            prompt: tokio::sync::Mutex::new(()),
            locked_until: Mutex::new(None),
            slots: Arc::new(tokio::sync::Semaphore::new(64)),
        });
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let shared = shared.clone();
                let Ok(permit) = shared.slots.clone().try_acquire_owned() else { continue };
                tokio::spawn(async move {
                    let _permit = permit;
                    let _ = serve(stream, shared).await;
                });
            }
        });
        Ok(Broker { task, dir })
    }
}

async fn serve(stream: tokio::net::UnixStream, shared: Arc<Shared>) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let mut reader = BufReader::new(stream.take(300));
    let mut line = String::new();
    if !matches!(tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await, Ok(Ok(n)) if n > 0) {
        return Ok(());
    }
    let mut stream = reader.into_inner().into_inner();
    let mut parts = line.trim_end().split(' ');
    let (host, port) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("CONNECT"), Some(h), Some(p), None) => match (h.to_ascii_lowercase(), p.parse::<u16>()) {
            (h, Ok(p)) if p != 0 && valid_host(&h) => (h, p),
            _ => return stream.write_all(b"NO\n").await,
        },
        _ => return stream.write_all(b"NO\n").await,
    };
    if !decide(&shared, &host, port).await {
        return stream.write_all(b"NO\n").await;
    }
    let literal = host.parse::<std::net::Ipv4Addr>().is_ok();
    let target = tokio::net::lookup_host((host.as_str(), port)).await.ok().and_then(|mut it| it.find(|a| !forbidden_addr(&a.ip(), literal)));
    let Some(target) = target else {
        return stream.write_all(b"ERR\n").await;
    };
    let Ok(Ok(mut remote)) = tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect(target)).await else {
        return stream.write_all(b"ERR\n").await;
    };
    stream.write_all(b"OK\n").await?;
    tokio::io::copy_bidirectional(&mut stream, &mut remote).await.map(|_| ())
}

async fn decide(shared: &Shared, host: &str, port: u16) -> bool {
    let key = format!("{host}:{port}");
    let known = |s: &Shared| -> Option<bool> {
        if rule_matches(&list_rules(&s.paths), &s.instance_id, host, port) {
            return Some(true);
        }
        let mut session = s.session.lock().unwrap();
        match session.get(&key) {
            Some((verdict, until)) if *until > Instant::now() => Some(*verdict),
            Some(_) => {
                session.remove(&key);
                None
            }
            None => None,
        }
    };
    if let Some(v) = known(shared) {
        return v;
    }
    let _turn = shared.prompt.lock().await;
    if let Some(v) = known(shared) {
        return v;
    }
    // Two unanswered prompts in a row means nobody is there: say no without asking for a minute, so the
    // game doesn't sit through a timeout for every address. Asking resumes afterwards.
    let locked = shared.locked_until.lock().unwrap().is_some_and(|t| t > Instant::now());
    let answer = if locked { None } else { ask(&shared.name, host, port).await };
    {
        let mut state = shared.locked_until.lock().unwrap();
        match (&answer, locked) {
            (Some(_), _) => *state = None,
            (None, false) => {
                // `strikes` rides in the lock: first miss arms a 0-length marker, second sets the minute.
                *state = match *state {
                    Some(t) if t <= Instant::now() => Some(Instant::now() + Duration::from_secs(60)),
                    _ => Some(Instant::now()),
                };
            }
            (None, true) => {}
        }
    }
    let long = Instant::now() + Duration::from_secs(60 * 60 * 24);
    match answer {
        Some(Answer::Allow) => {
            shared.session.lock().unwrap().insert(key.clone(), (true, long));
            true
        }
        Some(Answer::Always) => {
            let _ = add_rule(&shared.paths, Rule { instance: shared.instance_id.clone(), host: host.to_owned(), port });
            true
        }
        Some(Answer::Deny) => {
            shared.session.lock().unwrap().insert(key.clone(), (false, long));
            false
        }
        // Nobody answered: say no, and don't ask again for a minute.
        None => {
            shared.session.lock().unwrap().insert(key.clone(), (false, Instant::now() + Duration::from_secs(60)));
            false
        }
    }
}

/// A desktop notification with three buttons. No notification program, no click, or a timeout: `None`.
async fn ask(instance: &str, host: &str, port: u16) -> Option<Answer> {
    let shown: String = instance.chars().filter(|c| !c.is_control()).take(40).collect();
    let out = tokio::time::timeout(
        Duration::from_secs(25),
        tokio::process::Command::new("notify-send")
            .args(["-a", "Nexo", "-u", "critical", "-t", "20000", "-A", "allow=Allow", "-A", "always=Always", "-A", "deny=Deny"])
            .arg("--")
            .arg("Nexo sandbox")
            .arg(format!("{shown} wants to reach {host}:{port}"))
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    match String::from_utf8_lossy(&out.stdout).trim() {
        "allow" => Some(Answer::Allow),
        "always" => Some(Answer::Always),
        "deny" => Some(Answer::Deny),
        _ => None,
    }
}

// ---------------------------------------------------------------- the wrapper (inside the sandbox)

const PROXY_PORT: u16 = 9999;
const DNS_PORT: u16 = 5353;

/// `nexo --nexo-netwrap <broker socket> <program> [args…]`. Called first thing in `main`; never returns
/// when the flag is present. Any failure to set up the jail stops here: the game is not started.
pub fn run_netwrap() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_none_or(|a| a != "--nexo-netwrap") {
        return;
    }
    let code = match netwrap(&args[2..]) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("nexo sandbox: network setup failed, game not started: {err}");
            1
        }
    };
    std::process::exit(code);
}

fn find_tool(name: &str) -> std::result::Result<PathBuf, String> {
    ["/usr/bin", "/usr/sbin", "/bin", "/sbin"].iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file()).ok_or_else(|| format!("`{name}` not found in the sandbox"))
}

fn run_tool(name: &str, args: &[&str], stdin: Option<&str>) -> std::result::Result<(), String> {
    use std::io::Write;
    let mut child = std::process::Command::new(find_tool(name)?)
        .args(args)
        .stdin(if stdin.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    status.success().then_some(()).ok_or_else(|| format!("{name} {} failed ({status})", args.join(" ")))
}

fn netwrap(args: &[std::ffi::OsString]) -> std::result::Result<i32, String> {
    let socket = PathBuf::from(args.first().ok_or("no broker socket")?);
    let program = args.get(1).ok_or("no program")?;

    run_tool("ip", &["link", "set", "lo", "up"], None)?;
    // Without a route for "everywhere", connect() fails with "network unreachable" before the redirect.
    run_tool("ip", &["route", "add", "local", "0.0.0.0/0", "dev", "lo"], None)?;
    run_tool(
        "nft",
        &["-f", "-"],
        Some(&format!(
            "table ip nexo {{ chain out {{ type nat hook output priority -100; policy accept;\n\
             udp dport 53 redirect to :{DNS_PORT}\n\
             ip daddr 127.0.0.0/8 return\n\
             meta l4proto tcp redirect to :{PROXY_PORT}\n}}\n}}\n"
        )),
    )?;

    let listener = std::net::TcpListener::bind(("127.0.0.1", PROXY_PORT)).map_err(|e| format!("proxy port: {e}"))?;
    let dns = std::net::UdpSocket::bind(("127.0.0.1", DNS_PORT)).map_err(|e| format!("dns port: {e}"))?;
    drop_privileges()?;

    let names = Arc::new(Mutex::new(FakeNames::default()));
    {
        let names = names.clone();
        std::thread::spawn(move || dns_loop(dns, names));
    }
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let (names, socket) = (names.clone(), socket.clone());
            std::thread::spawn(move || {
                let _ = proxy_conn(conn, &names, &socket);
            });
        }
    });

    let status = std::process::Command::new(program).args(&args[2..]).status().map_err(|e| format!("starting the game: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

/// Gives up every capability for good. Nothing the game does can edit the redirect afterwards.
fn drop_privileges() -> std::result::Result<(), String> {
    #[repr(C)]
    struct Header {
        version: u32,
        pid: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }
    unsafe {
        for cap in 0..64 {
            if libc::prctl(libc::PR_CAPBSET_DROP, cap, 0, 0, 0) != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINVAL) {
                return Err(format!("dropping capability {cap}: {}", std::io::Error::last_os_error()));
            }
        }
        let header = Header { version: 0x2008_0522, pid: 0 };
        let data = [Data { effective: 0, permitted: 0, inheritable: 0 }; 2];
        if libc::syscall(libc::SYS_capset, &header, data.as_ptr()) != 0 {
            return Err(format!("capset: {}", std::io::Error::last_os_error()));
        }
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return Err("no_new_privs failed".into());
        }
    }
    // Prove it: CapEff and CapBnd must read zero.
    let status = std::fs::read_to_string("/proc/self/status").map_err(|e| e.to_string())?;
    let zero = |key: &str| status.lines().find(|l| l.starts_with(key)).is_some_and(|l| l.trim_end().ends_with(&"0".repeat(16)) && l.split_whitespace().nth(1).is_some_and(|v| v.trim_start_matches('0').is_empty()));
    (zero("CapEff:") && zero("CapBnd:")).then_some(()).ok_or_else(|| "capabilities were not fully dropped".into())
}

/// Names the game asked about, each standing behind a made-up address in 198.18.0.0/15.
#[derive(Default)]
pub(super) struct FakeNames {
    pub(super) by_name: HashMap<String, [u8; 4]>,
    pub(super) by_ip: HashMap<[u8; 4], String>,
    next: u32,
}

impl FakeNames {
    fn address(&mut self, name: &str) -> [u8; 4] {
        if let Some(ip) = self.by_name.get(name) {
            return *ip;
        }
        self.next = self.next % 131_000 + 1;
        let ip = [198, 18 + (self.next >> 16) as u8, (self.next >> 8) as u8, self.next as u8];
        if let Some(old) = self.by_ip.insert(ip, name.to_owned()) {
            self.by_name.remove(&old);
        }
        self.by_name.insert(name.to_owned(), ip);
        ip
    }
}

/// Reads the question out of a DNS query: `(name, type, end offset)`.
fn parse_question(q: &[u8]) -> Option<(String, u16, usize)> {
    if q.len() < 17 || u16::from_be_bytes([q[4], q[5]]) != 1 || q[2] & 0x80 != 0 {
        return None;
    }
    let (mut at, mut name) = (12, String::new());
    loop {
        let len = *q.get(at)? as usize;
        at += 1;
        if len == 0 {
            break;
        }
        if len > 63 {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(&String::from_utf8_lossy(q.get(at..at + len)?).to_ascii_lowercase());
        at += len;
    }
    let qtype = u16::from_be_bytes([*q.get(at)?, *q.get(at + 1)?]);
    Some((name, qtype, at + 4))
}

/// The answer to one DNS query: an `A` record pointing at a made-up address, nothing for other types.
pub(super) fn dns_answer(query: &[u8], names: &Mutex<FakeNames>) -> Option<Vec<u8>> {
    let (name, qtype, end) = parse_question(query)?;
    let mut out = query.get(..end)?.to_vec();
    out[2] = 0x81;
    out[3] = 0x80;
    out[6..12].fill(0);
    if qtype == 1 && valid_host(&name) {
        let ip = names.lock().unwrap().address(&name);
        out[7] = 1;
        out.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
        out.extend_from_slice(&ip);
    }
    Some(out)
}

fn dns_loop(socket: std::net::UdpSocket, names: Arc<Mutex<FakeNames>>) {
    let mut buf = [0u8; 512];
    while let Ok((n, from)) = socket.recv_from(&mut buf) {
        if let Some(reply) = dns_answer(&buf[..n], &names) {
            let _ = socket.send_to(&reply, from);
        }
    }
}

fn original_dst(conn: &std::net::TcpStream) -> Option<(std::net::Ipv4Addr, u16)> {
    use std::os::fd::AsRawFd;
    let mut addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    // SO_ORIGINAL_DST (80) at level SOL_IP: where the connection was headed before the redirect.
    let rc = unsafe { libc::getsockopt(conn.as_raw_fd(), libc::SOL_IP, 80, &mut addr as *mut _ as *mut libc::c_void, &mut len) };
    (rc == 0).then(|| (std::net::Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr)), u16::from_be(addr.sin_port)))
}

fn proxy_conn(conn: std::net::TcpStream, names: &Mutex<FakeNames>, socket: &Path) -> std::io::Result<()> {
    use std::io::{BufReader, Write};
    let (ip, port) = original_dst(&conn).ok_or_else(|| std::io::Error::other("no original destination"))?;
    let octets = ip.octets();
    let host = names.lock().unwrap().by_ip.get(&octets).cloned().unwrap_or_else(|| ip.to_string());
    let mut broker = std::os::unix::net::UnixStream::connect(socket)?;
    broker.write_all(format!("CONNECT {host} {port}\n").as_bytes())?;
    let mut reply = String::new();
    BufReader::new(broker.try_clone()?).take_line(&mut reply)?;
    if reply.trim() != "OK" {
        return Ok(()); // dropping `conn` refuses the connection
    }
    let (mut c_read, mut b_write) = (conn.try_clone()?, broker.try_clone()?);
    let up = std::thread::spawn(move || {
        let _ = std::io::copy(&mut c_read, &mut b_write);
        let _ = b_write.shutdown(std::net::Shutdown::Write);
    });
    let (mut b_read, mut c_write) = (broker, conn);
    let _ = std::io::copy(&mut b_read, &mut c_write);
    let _ = c_write.shutdown(std::net::Shutdown::Write);
    let _ = up.join();
    Ok(())
}

/// `BufRead::read_line` would swallow bytes after the newline into its buffer; the broker only ever
/// sends `OK\n` first, but a byte-wise read keeps the stream position exact.
trait TakeLine {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<()>;
}
impl<R: std::io::Read> TakeLine for std::io::BufReader<R> {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<()> {
        let mut byte = [0u8; 1];
        let inner = self.get_mut();
        while out.len() < 16 && inner.read(&mut byte)? == 1 && byte[0] != b'\n' {
            out.push(byte[0] as char);
        }
        Ok(())
    }
}

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_reads_the_old_bool_and_the_new_names() {
        let read = |s: &str| serde_json::from_str::<NetworkMode>(s).unwrap();
        assert_eq!(read("true"), NetworkMode::Open);
        assert_eq!(read("false"), NetworkMode::Closed);
        assert_eq!(read("\"approve\""), NetworkMode::Approve);
        assert_eq!(serde_json::to_string(&NetworkMode::Approve).unwrap(), "\"approve\"");
    }

    #[test]
    fn rules_match_exact_hosts_and_subdomains_only_for_the_right_instance() {
        let rules = vec![
            Rule { instance: "a".into(), host: "example.com".into(), port: 443 },
            Rule { instance: "a".into(), host: "*.mojang.com".into(), port: 0 },
        ];
        assert!(rule_matches(&rules, "a", "example.com", 443));
        assert!(!rule_matches(&rules, "a", "www.example.com", 443));
        assert!(rule_matches(&rules, "a", "sessionserver.mojang.com", 443));
        assert!(!rule_matches(&rules, "a", "mojang.com", 443));
        assert!(!rule_matches(&rules, "a", "evilmojang.com", 443));
        assert!(!rule_matches(&rules, "b", "example.com", 443));
    }

    #[test]
    fn hosts_are_checked_before_anything_dials() {
        assert!(valid_host("play.example.com") && valid_host("1.2.3.4"));
        for bad in ["", "a b", "a/b", "-x.com", "x..com", "a\nb", "[::1]", "ex@mple.com"] {
            assert!(!valid_host(bad), "{bad}");
        }
        assert!(forbidden_addr(&"127.0.0.1".parse().unwrap(), true));
        assert!(forbidden_addr(&"169.254.169.254".parse().unwrap(), true));
        assert!(forbidden_addr(&"::1".parse().unwrap(), true));
        assert!(forbidden_addr(&"192.168.1.1".parse().unwrap(), false) && !forbidden_addr(&"192.168.1.1".parse().unwrap(), true));
        assert!(forbidden_addr(&"::ffff:127.0.0.1".parse().unwrap(), false) && !forbidden_addr(&"::ffff:8.8.8.8".parse().unwrap(), false));
        assert!(!forbidden_addr(&"93.184.216.34".parse().unwrap(), false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dns_answers_a_with_a_made_up_address_and_nothing_for_aaaa() {
        let query = |qtype: u8| {
            let mut q = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
            q.extend_from_slice(b"\x07example\x03com\x00");
            q.extend_from_slice(&[0, qtype, 0, 1]);
            q
        };
        let names = std::sync::Mutex::new(super::linux::FakeNames::default());
        let a = super::linux::dns_answer(&query(1), &names).unwrap();
        assert_eq!(&a[6..8], &[0, 1]);
        let ip = [a[a.len() - 4], a[a.len() - 3], a[a.len() - 2], a[a.len() - 1]];
        assert_eq!(ip[0], 198);
        assert_eq!(names.lock().unwrap().by_ip.get(&ip).unwrap(), "example.com");
        // The same name keeps its address.
        assert_eq!(super::linux::dns_answer(&query(1), &names).unwrap(), a);
        let aaaa = super::linux::dns_answer(&query(28), &names).unwrap();
        assert_eq!(&aaaa[6..8], &[0, 0]);
        assert!(super::linux::dns_answer(&[0; 5], &names).is_none());
    }
}
