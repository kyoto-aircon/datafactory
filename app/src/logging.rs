//! Minimal file logging for the GUI-subsystem binary.
//!
//! On Windows the app is built with `windows_subsystem = "windows"`, so no
//! console is attached: stdout/stderr and the default panic message go nowhere.
//! This module installs a panic hook that appends panic messages to a log file
//! and writes one startup line, so crashes are never silently lost.
//! std-only, no dependencies.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// Log file location: `%LOCALAPPDATA%\DataFactory\datafactory.log` on Windows,
/// `std::env::temp_dir()/datafactory.log` elsewhere.
pub fn log_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir).join("DataFactory").join("datafactory.log");
    }
    std::env::temp_dir().join("datafactory.log")
}

fn append(line: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{}", line);
    }
}

/// UTC timestamp as `YYYY-MM-DD HH:MM:SS` (std-only, no chrono).
fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m,
        d,
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60
    )
}

/// Install the panic hook and write a startup line. Call once at the top of `main`.
pub fn init() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = info.payload();
        let message = if let Some(s) = payload.downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = payload.downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string payload>".to_string()
        };
        let line = format!(
            "[{}] PANIC at {}: {} (set RUST_BACKTRACE=1 for a full backtrace)",
            timestamp(),
            location,
            message
        );
        eprintln!("{}", line);
        append(&line);
    }));
    append(&format!(
        "[{}] datafactory started (pid {}), logging to {}",
        timestamp(),
        std::process::id(),
        log_path().display()
    ));
}
