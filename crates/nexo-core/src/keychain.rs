//! The account-store key held in the OS keyring, shared with Nexo Mod's
//! `KeychainKey.java`: one 32-byte AES key under service `nexomod`, account
//! `accounts-key`, stored Base64.
//!
//! Deliberately the same command-line tools the Mod uses (`secret-tool`,
//! `/usr/bin/security`, PowerShell's `PasswordVault`) rather than a keyring
//! crate. On macOS a keychain item trusts the program that created it, so both
//! halves going through `/usr/bin/security` means either one can read the
//! item the other made without an extra "allow access" prompt; on Windows a
//! crate would use the classic Credential Manager, a different store from
//! `PasswordVault`, and the two would never see each other's key.
//!
//! Fails soft like the Java side: no tool, no running keyring, a dismissed
//! unlock prompt all yield `None`, and the caller keeps the hardware key.
//! Only the Linux path has been run; macOS and Windows follow each tool's
//! documented behaviour, as on the Java side.

use base64::Engine;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

const SERVICE: &str = "nexomod";
const ACCOUNT: &str = "accounts-key";
const TIMEOUT: Duration = Duration::from_secs(20);

const WIN_PREAMBLE: &str = "[void][Windows.Security.Credentials.PasswordVault,Windows.Security.Credentials,ContentType=WindowsRuntime]; $v = New-Object Windows.Security.Credentials.PasswordVault;";

/// How long a failed lookup is remembered, so a dismissed unlock prompt is not
/// re-shown on every account read, yet a transient lock doesn't switch the
/// keyring copy off for the whole session.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// The shared key, created on first use. A found key is kept for the process;
/// a failure is only remembered for [`RETRY_AFTER`].
///
/// `keychain_file` is the store copy encrypted under this key. If it exists
/// while the keyring says "no such entry", that answer is not trusted and no
/// replacement key is minted, since that would orphan the copy.
pub async fn key(keychain_file: &Path) -> Option<[u8; 32]> {
    // (found key, when the last attempt failed). The lock also serialises two
    // concurrent callers so they can't both mint a key.
    static STATE: tokio::sync::Mutex<(Option<[u8; 32]>, Option<std::time::Instant>)> =
        tokio::sync::Mutex::const_new((None, None));
    let mut state = STATE.lock().await;
    if state.0.is_some() {
        return state.0;
    }
    if state.1.is_some_and(|failed| failed.elapsed() < RETRY_AFTER) {
        return None;
    }
    let found = resolve(keychain_file).await;
    *state = (found, if found.is_none() { Some(std::time::Instant::now()) } else { None });
    found
}

async fn resolve(keychain_file: &Path) -> Option<[u8; 32]> {
    let stored = match lookup().await {
        Ok(stored) => stored,
        Err(reason) => {
            tracing::warn!(reason, "OS keyring unavailable; using the hardware key only");
            return None;
        }
    };
    if let Some(value) = stored {
        return decode(&value);
    }
    if keychain_file.exists() {
        tracing::warn!("keyring entry reported missing but the keyring copy exists; not creating a new key");
        return None;
    }
    let mut raw = [0u8; 32];
    if let Err(err) = getrandom::fill(&mut raw) {
        tracing::warn!(%err, "no OS randomness for the account key");
        return None;
    }
    if !store(&base64::engine::general_purpose::STANDARD.encode(raw)).await {
        return None;
    }
    tracing::info!("created the account key in the OS keyring");
    // Nexo Mod may have minted one at the same moment; read back whichever
    // write landed. This narrows that race, it doesn't close it: if both read
    // back their own write, each keeps its key until the next restart.
    lookup().await.ok().flatten().and_then(|value| decode(&value))
}

fn decode(value: &str) -> Option<[u8; 32]> {
    let raw = base64::engine::general_purpose::STANDARD.decode(value.trim()).ok();
    let key = raw.and_then(|raw| <[u8; 32]>::try_from(raw).ok());
    if key.is_none() {
        // Never overwritten: an entry we don't understand isn't ours to replace.
        tracing::warn!("keyring entry is not a 32-byte Base64 key; ignoring it");
    }
    key
}

/// `Ok(None)` only for each tool's definite "no such entry". Anything else
/// (locked keyring, dead daemon, timeout) is an error, so it can never lead
/// to a fresh key overwriting a real one.
async fn lookup() -> Result<Option<String>, String> {
    let out = if cfg!(windows) {
        let script = format!(
            "{WIN_PREAMBLE} try {{ $c = $v.Retrieve('{SERVICE}','{ACCOUNT}'); $c.RetrievePassword(); $c.Password }} catch {{ if ($_.Exception.HResult -eq -2147023728) {{ exit 3 }} else {{ exit 4 }} }}"
        );
        run(None, &powershell(), &["-NoProfile", "-NonInteractive", "-Command", &script]).await
    } else if cfg!(target_os = "macos") {
        run(None, "/usr/bin/security", &["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"]).await
    } else {
        run(None, "secret-tool", &["lookup", "service", SERVICE, "account", ACCOUNT]).await
    }?;
    let value = out.stdout.trim();
    if out.code == 0 && !value.is_empty() {
        return Ok(Some(value.to_string()));
    }
    let not_found = if cfg!(windows) {
        out.code == 3
    } else if cfg!(target_os = "macos") {
        out.code == 44
    } else {
        // secret-tool prints nothing on a real miss; a dismissed prompt or dbus error prints text.
        out.code == 1 && value.is_empty() && out.stderr.trim().is_empty()
    };
    if not_found {
        Ok(None)
    } else {
        Err(format!("keyring lookup failed (exit {})", out.code))
    }
}

async fn store(value: &str) -> bool {
    let result = if cfg!(windows) {
        let script = format!(
            "{WIN_PREAMBLE} $p = [Console]::In.ReadLine(); $v.Add((New-Object Windows.Security.Credentials.PasswordCredential('{SERVICE}','{ACCOUNT}',$p)))"
        );
        run(Some(value), &powershell(), &["-NoProfile", "-NonInteractive", "-Command", &script]).await
    } else if cfg!(target_os = "macos") {
        // ponytail: the value is an argument, visible in the process list for a few ms.
        // It's a random key, not a token; same trade-off as the Java side.
        run(None, "/usr/bin/security", &["add-generic-password", "-U", "-s", SERVICE, "-a", ACCOUNT, "-w", value]).await
    } else {
        run(Some(value), "secret-tool", &["store", "--label=Nexo Mod account key", "service", SERVICE, "account", ACCOUNT]).await
    };
    match result {
        Ok(out) if out.code == 0 => true,
        Ok(out) => {
            tracing::warn!(code = out.code, "could not write to the OS keyring");
            false
        }
        Err(reason) => {
            tracing::warn!(reason, "could not write to the OS keyring");
            false
        }
    }
}

/// Absolute, so a `powershell.exe` planted next to a portable `nexo.exe`
/// (Windows searches the exe's own folder first) never sees the key.
fn powershell() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe")
}

struct Output {
    code: i32,
    stdout: String,
    stderr: String,
}

async fn run(stdin: Option<&str>, program: &str, args: &[&str]) -> Result<Output, String> {
    use tokio::io::AsyncWriteExt;
    let mut command = tokio::process::Command::new(program);
    crate::util::no_window_async(&mut command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|err| format!("{program}: {err}"))?;
    // With no value the pipe is dropped right here, closing the child's stdin.
    if let (Some(mut pipe), Some(value)) = (child.stdin.take(), stdin) {
        pipe.write_all(format!("{value}\n").as_bytes()).await.map_err(|err| err.to_string())?;
    }
    let output = tokio::time::timeout(TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| format!("{program} timed out"))?
        .map_err(|err| err.to_string())?;
    Ok(Output {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn decode_accepts_only_a_32_byte_key() {
        let good = "A".repeat(43) + "=";
        assert!(super::decode(&format!("{good}\n")).is_some(), "trailing newline is trimmed");
        assert!(super::decode("AAAA").is_none());
        assert!(super::decode("not base64!").is_none());
    }
}
