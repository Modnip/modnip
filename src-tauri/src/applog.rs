//! A small log for troubleshooting, kept in the app's data folder (logs\modnip.log).
//!
//! Records errors the app shows, failed requests, important actions and crashes. It never
//! holds API keys or passwords: every line goes through `redact`, which also swaps the
//! user's home folder for "~" and hides network share server names. Nothing leaves the
//! PC unless the user sends a report.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

const MAX_BYTES: u64 = 1_000_000;
const KEEP_OLD: usize = 2;

static WRITE: Mutex<()> = Mutex::new(());
/// Values that must never appear in the log (API keys, share user names).
static SECRETS: RwLock<Vec<String>> = RwLock::new(Vec::new());

pub fn dir() -> PathBuf {
    crate::state::app_dir().join("logs")
}

fn file() -> PathBuf {
    dir().join("modnip.log")
}

/// Never write this value, wherever it turns up.
pub fn add_secret(value: &str) {
    let value = value.trim();
    if value.len() >= 4 {
        let mut s = SECRETS.write().unwrap();
        if !s.iter().any(|v| v == value) {
            s.push(value.to_string());
        }
    }
}

/// Removes secrets, long key-like tokens, the home folder and share server names.
pub fn redact(text: &str) -> String {
    let mut out = text.to_string();
    for secret in SECRETS.read().unwrap().iter() {
        out = out.replace(secret.as_str(), "[hidden]");
    }
    if let Some(home) = dirs::home_dir() {
        let home = home.to_string_lossy().to_string();
        for form in [home.clone(), home.replace('\\', "/")] {
            out = replace_ignore_case(&out, &form, "~");
        }
    }
    hide_share_servers(&hide_long_tokens(&out))
}

fn replace_ignore_case(text: &str, find: &str, with: &str) -> String {
    if find.is_empty() {
        return text.to_string();
    }
    let (lower, needle) = (text.to_ascii_lowercase(), find.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (i, _) in lower.match_indices(&needle) {
        if i < last {
            continue;
        }
        out.push_str(&text[last..i]);
        out.push_str(with);
        last = i + find.len();
    }
    out.push_str(&text[last..]);
    out
}

/// Any run of 40 or more key-like characters (API keys, tokens) becomes "[hidden]".
fn hide_long_tokens(text: &str) -> String {
    let is_tok = |c: char| c.is_ascii_alphanumeric() || "$./+=_-".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        // Paths and URLs are long too, but have separators; a key is one unbroken word.
        let key_like = run.chars().count() >= 40 && !run.contains('/') && run.chars().any(|c| c.is_ascii_digit());
        out.push_str(if key_like { "[hidden]" } else { run.as_str() });
        run.clear();
    };
    for c in text.chars() {
        if is_tok(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// "\\server\share\x" becomes "\\[server]\share\x", so home server names stay private.
fn hide_share_servers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(r"\\") {
        out.push_str(&rest[..i + 2]);
        let after = &rest[i + 2..];
        let end = after.find(|c: char| c == '\\' || c == '/' || c.is_whitespace() || c == '"' || c == '\'').unwrap_or(after.len());
        if end > 0 && !after.starts_with('?') && !after.starts_with('.') {
            out.push_str("[server]");
        } else {
            out.push_str(&after[..end]);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// "2026-12-24 05:12:09" in UTC, without a date library.
pub fn timestamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// A short code for an error, like "E-7F3A", shown in the message and written in the log.
pub fn error_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let n = nanos ^ COUNT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9);
    format!("E-{:04X}", (n ^ (n >> 16)) & 0xFFFF)
}

/// Adds one line: "time  LEVEL  area  message".
pub fn write(level: &str, area: &str, message: &str) {
    // Tests don't write into the real log.
    if cfg!(test) { return; }
    let line = format!("{}  {:<5}  {}  {}\n", timestamp(), level, area, redact(message).replace(['\r', '\n'], " "));
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let _ = fs::create_dir_all(dir());
    rotate();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file()) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn info(area: &str, message: &str) {
    write("INFO", area, message);
}

/// Logs an error and returns its code.
pub fn error(area: &str, message: &str) -> String {
    let id = error_id();
    write("ERROR", area, &format!("{id} {message}"));
    id
}

fn rotate() {
    let path = file();
    if fs::metadata(&path).map(|m| m.len() < MAX_BYTES).unwrap_or(true) {
        return;
    }
    for n in (1..KEEP_OLD).rev() {
        let _ = fs::rename(dir().join(format!("modnip.{n}.log")), dir().join(format!("modnip.{}.log", n + 1)));
    }
    let _ = fs::rename(&path, dir().join("modnip.1.log"));
}

/// Crashes in the Rust side go to the log too, then on to the usual handler.
pub fn catch_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".into());
        write("CRASH", "app", &format!("{what}{place}"));
        previous(info);
    }));
}

/// The newest warnings and errors, newest last.
pub fn recent_problems(limit: usize) -> Vec<String> {
    let text = fs::read_to_string(file()).unwrap_or_default();
    let mut lines: Vec<String> = text.lines()
        .filter(|l| l.contains("  ERROR  ") || l.contains("  WARN   ") || l.contains("  WARN  ") || l.contains("  CRASH  "))
        .map(str::to_string).collect();
    if lines.len() < limit {
        // Include the previous file when this one is new.
        let older = fs::read_to_string(dir().join("modnip.1.log")).unwrap_or_default();
        let mut prev: Vec<String> = older.lines().filter(|l| l.contains("  ERROR  ") || l.contains("  CRASH  ")).map(str::to_string).collect();
        prev.append(&mut lines);
        lines = prev;
    }
    let skip = lines.len().saturating_sub(limit);
    lines.into_iter().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_keys_homes_and_servers() {
        add_secret("my-secret-share-user");
        let home = dirs::home_dir().unwrap().to_string_lossy().to_string();
        let text = format!(
            r"key $2a$10$abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWX1 at {home}\mods, \\nas\backups\Modnip as my-secret-share-user, https://api.curseforge.com/v1/games/1/version-types"
        );
        let out = redact(&text);
        assert!(!out.contains("abcdefghij"), "{out}");
        assert!(!out.contains(&home), "{out}");
        assert!(out.contains(r"~\mods"), "{out}");
        assert!(out.contains(r"\\[server]\backups\Modnip"), "{out}");
        assert!(!out.contains("my-secret-share-user"), "{out}");
        assert!(out.contains("https://api.curseforge.com/v1/games/1/version-types"), "URLs stay readable: {out}");
    }

    #[test]
    fn makes_readable_times_and_codes() {
        let t = timestamp();
        assert_eq!(t.len(), 19);
        assert!(t.starts_with("20"));
        let id = error_id();
        assert!(id.starts_with("E-") && id.len() == 6, "{id}");
    }
}
