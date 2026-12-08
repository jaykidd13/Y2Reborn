//! Podcast feeds and episode audio over HTTP(S) through the system curl, so
//! TLS and certificates come from the platform (Y2Linux ships curl and the
//! CA bundle). Errors are worded for the UI.
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

/// Feeds larger than this are refused (long-running shows reach a few MB).
pub const MAX_FEED_BYTES: u64 = 8 * 1024 * 1024;
/// Episodes larger than this are refused.
pub const MAX_EPISODE_BYTES: u64 = 1024 * 1024 * 1024;
const USER_AGENT: &str = "Reborn music player for Innioasis Y2 (Y2Linux)";

/// `plain_ok` allows plain HTTP, for the address and its redirects; only
/// feeds listed as `http://` and their audio need it.
fn curl(url: &str, max_bytes: u64, plain_ok: bool) -> Result<Command, String> {
    if !reborn_core::podcasts::is_web_address(url) {
        return Err("Not a web address".into());
    }
    let protocols = if plain_ok { "=http,https" } else { "=https" };
    let mut command = Command::new("curl");
    command
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-redirs",
            "10",
            "--proto",
            protocols,
            "--proto-redir",
            protocols,
            "--user-agent",
            USER_AGENT,
            "--connect-timeout",
            "15",
            "--max-filesize",
            &max_bytes.to_string(),
        ])
        .stdin(Stdio::null());
    Ok(command)
}

/// The feed at `url`.
pub fn feed(url: &str, plain_ok: bool) -> Result<Vec<u8>, String> {
    let out = curl(url, MAX_FEED_BYTES, plain_ok)?
        .args(["--max-time", "60", url])
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !out.status.success() {
        return Err(failure(out.status.code()));
    }
    Ok(out.stdout)
}

/// Downloads `url` into `dest` (replacing it). A transfer that stalls for a
/// minute is given up.
pub fn download(url: &str, dest: &Path, plain_ok: bool) -> Result<(), String> {
    download_cancellable(url, dest, plain_ok, &AtomicBool::new(false))
}

/// Runs curl as a child so the worker can terminate an in-flight transfer.
/// The caller owns the cancellation flag and may set it from the UI thread.
pub fn download_cancellable(
    url: &str,
    dest: &Path,
    plain_ok: bool,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Download cancelled".into());
    }
    let mut child = curl(url, MAX_EPISODE_BYTES, plain_ok)?
        .args(["--speed-limit", "1000", "--speed-time", "60", "--output"])
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    let status = wait_or_cancel(&mut child, cancelled)?;
    if !status.success() {
        return Err(failure(status.code()));
    }
    Ok(())
}

fn wait_or_cancel(child: &mut Child, cancelled: &AtomicBool) -> Result<std::process::ExitStatus, String> {
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Download cancelled".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Couldn't monitor download: {error}"));
            }
        }
    }
}

fn failure(code: Option<i32>) -> String {
    match code {
        Some(6) => "No internet connection".into(),
        Some(7) => "Couldn't reach the podcast's server".into(),
        Some(22) => "The podcast's server refused the request".into(),
        Some(23) => "Couldn't write to the SD card".into(),
        Some(28) => "The podcast's server timed out".into(),
        Some(35 | 60) => "Secure connection failed (check the clock)".into(),
        Some(63) => "Too large to download".into(),
        code => format!("Download failed (curl {code:?})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_download_never_spawns_curl() {
        let cancelled = AtomicBool::new(true);
        let dest = std::env::temp_dir().join("reborn-cancelled-download.part");
        assert_eq!(
            download_cancellable("https://media.example.org/episode.mp3", &dest, false, &cancelled),
            Err("Download cancelled".into())
        );
        assert!(!dest.exists());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_kills_a_running_child_process() {
        use std::sync::Arc;
        let cancelled = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancelled);
        let mut child = Command::new("sh")
            .args(["-c", "exec sleep 5"])
            .spawn()
            .unwrap();
        let setter = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            trigger.store(true, Ordering::Release);
        });
        let result = wait_or_cancel(&mut child, &cancelled);
        setter.join().unwrap();
        assert_eq!(result.unwrap_err(), "Download cancelled");
        assert!(child.try_wait().unwrap().is_some());
    }

    #[test]
    fn only_web_addresses_reach_curl() {
        assert!(feed("--output=/etc/x", true).is_err());
        assert!(download("file:///etc/passwd", Path::new("/tmp/x"), true).is_err());
        assert_eq!(failure(Some(6)), "No internet connection");
    }
}
