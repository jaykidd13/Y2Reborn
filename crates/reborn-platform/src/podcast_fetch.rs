//! Podcast feeds and episode audio over HTTP(S) through the system curl, so
//! TLS and certificates come from the platform (Y2Linux ships curl and the
//! CA bundle). Errors are worded for the UI.
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::sync_channel,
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

/// Reads at most max_bytes plus one byte, so unknown-length/chunked responses
/// cannot make the feed parser buffer an unbounded body.
fn read_bounded(reader: impl Read, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Couldn't read podcast feed: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("Feed too large".into());
    }
    Ok(bytes)
}

/// The feed at `url`. The reader-side limit is authoritative even when the
/// server omits Content-Length or the platform curl predates 8.4.0.
pub fn feed(url: &str, plain_ok: bool) -> Result<Vec<u8>, String> {
    let mut child = curl(url, MAX_FEED_BYTES, plain_ok)?
        .args(["--max-time", "60", url])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Couldn't read podcast feed".into());
    };
    let bytes = match read_bounded(stdout, MAX_FEED_BYTES) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let status = child.wait().map_err(|e| format!("Couldn't wait for curl: {e}"))?;
    if !status.success() {
        return Err(failure(status.code()));
    }
    Ok(bytes)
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
        .args(["--speed-limit", "1000", "--speed-time", "60", url])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    download_child_to_file(child, dest, cancelled, MAX_EPISODE_BYTES)
}


/// Streams a child process into a destination under a hard byte cap. The
/// one-chunk channel keeps cancellation responsive even while stdout reads
/// are blocked waiting for network data.
fn download_child_to_file(
    mut child: Child,
    dest: &Path,
    cancelled: &AtomicBool,
    max_bytes: u64,
) -> Result<(), String> {
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Couldn't read podcast download".into());
    };
    let (sender, receiver) = sync_channel::<Result<Vec<u8>, String>>(1);
    let reader = thread::spawn(move || {
        let mut stdout = stdout;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            match stdout.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    if sender.send(Ok(buffer[..count].to_vec())).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = sender.send(Err(format!("Couldn't read podcast download: {error}")));
                    break;
                }
            }
        }
    });

    let mut output = match OpenOptions::new().write(true).create(true).truncate(true).open(dest) {
        Ok(output) => output,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            drop(receiver);
            let _ = reader.join();
            return Err(format!("Couldn't write to the SD card: {error}"));
        }
    };
    let mut total = 0u64;
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            drop(receiver);
            let _ = reader.join();
            let _ = std::fs::remove_file(dest);
            return Err("Download cancelled".into());
        }
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(chunk)) => {
                if let Err(error) = write_bounded_chunk(&mut output, &chunk, &mut total, max_bytes) {
                    let _ = child.kill();
                    let _ = child.wait();
                    drop(receiver);
                    let _ = reader.join();
                    let _ = std::fs::remove_file(dest);
                    return Err(error);
                }
            }
            Ok(Err(error)) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(receiver);
                let _ = reader.join();
                let _ = std::fs::remove_file(dest);
                return Err(error);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if reader.join().is_err() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(dest);
        return Err("Podcast download reader stopped unexpectedly".into());
    }
    if let Err(error) = output.flush() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(dest);
        return Err(format!("Couldn't write to the SD card: {error}"));
    }
    drop(output);
    let status = match child.wait() {
        Ok(status) => status,
        Err(error) => {
            let _ = std::fs::remove_file(dest);
            return Err(format!("Couldn't wait for curl: {error}"));
        }
    };
    if !status.success() {
        let _ = std::fs::remove_file(dest);
        return Err(failure(status.code()));
    }
    Ok(())
}

fn write_bounded_chunk(
    output: &mut impl Write,
    chunk: &[u8],
    total: &mut u64,
    max_bytes: u64,
) -> Result<(), String> {
    let next = total
        .checked_add(chunk.len() as u64)
        .ok_or_else(|| "Too large to download".to_owned())?;
    if next > max_bytes {
        return Err("Too large to download".into());
    }
    output
        .write_all(chunk)
        .map_err(|error| format!("Couldn't write to the SD card: {error}"))?;
    *total = next;
    Ok(())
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
    fn feed_reader_enforces_the_limit_without_content_length() {
        assert_eq!(read_bounded(&b"1234"[..], 4).unwrap(), b"1234");
        assert_eq!(read_bounded(&b"12345"[..], 4), Err("Feed too large".into()));
    }

    #[test]
    fn episode_writer_enforces_limit_before_writing_over_limit_chunk() {
        let mut output = Vec::new();
        let mut total = 0;
        write_bounded_chunk(&mut output, b"1234", &mut total, 4).unwrap();
        assert_eq!(output, b"1234");
        assert_eq!(
            write_bounded_chunk(&mut output, b"5", &mut total, 4),
            Err("Too large to download".into())
        );
        assert_eq!(output, b"1234");
        assert_eq!(total, 4);
    }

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

    #[test]
    fn child_download_accepts_exact_limit_and_rejects_over_limit() {
        let dest = std::env::temp_dir().join(format!(
            "reborn-bounded-episode-{}.part",
            std::process::id()
        ));
        let child = Command::new("sh")
            .args(["-c", "printf 1234"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        download_child_to_file(child, &dest, &AtomicBool::new(false), 4).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"1234");

        let child = Command::new("sh")
            .args(["-c", "printf 12345"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        assert_eq!(
            download_child_to_file(child, &dest, &AtomicBool::new(false), 4),
            Err("Too large to download".into())
        );
        assert!(!dest.exists());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_kills_child_during_streamed_download() {
        use std::sync::Arc;
        let cancelled = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancelled);
        let setter = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            trigger.store(true, Ordering::Release);
        });
        let child = Command::new("sh")
            .args(["-c", "while :; do printf x; done"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let dest = std::env::temp_dir().join(format!(
            "reborn-cancelled-stream-{}.part",
            std::process::id()
        ));
        let result = download_child_to_file(child, &dest, &cancelled, MAX_EPISODE_BYTES);
        setter.join().unwrap();
        assert_eq!(result, Err("Download cancelled".into()));
        assert!(!dest.exists());
    }

    #[test]
    fn only_web_addresses_reach_curl() {
        assert!(feed("--output=/etc/x", true).is_err());
        assert!(download("file:///etc/passwd", Path::new("/tmp/x"), true).is_err());
        assert_eq!(failure(Some(6)), "No internet connection");
    }
}
