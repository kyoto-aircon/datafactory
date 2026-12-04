//! Send feedback: open a pre-filled GitHub "new issue" form in the user's own
//! browser (issue #33). The app never posts anything and stores no
//! credentials — no auth, no OAuth, no token: the user reviews the pre-filled
//! form in the browser and submits (or edits, or discards) it there.
//!
//! Networking follows how the app already talks to the outside world
//! (`updates.rs`): shell out to an external program with
//! `std::process::Command` — `cmd /C start` on Windows, `open` on macOS,
//! `xdg-open` elsewhere. No HTTP client, no new crate dependency.
//!
//! URL shape:
//! `https://github.com/kyoto-aircon/datafactory/issues/new?title=…&body=…&labels=desktop-app-feedback`
//!
//! The body carries the message typed in the app plus the context a maintainer
//! would ask for anyway: app version (+ short commit), OS/arch, and the tail of
//! the app log (`logging::log_path`).

use std::process::Command;

/// GitHub's "new issue" form for this repo.
pub const ISSUES_NEW: &str = "https://github.com/kyoto-aircon/datafactory/issues/new";
/// Label the pre-filled form applies. **It must exist on the repository** or
/// GitHub ignores it silently (the issue is still created, just unlabelled) —
/// the app reports, it does not create labels.
pub const LABEL: &str = "desktop-app-feedback";
/// Cap on the typed message, in chars (counted before encoding).
pub const MESSAGE_MAX: usize = 1_000;
/// Cap on the app-log tail, in chars.
pub const LOG_TAIL_MAX: usize = 1_500;
/// Cap on the whole body, in chars. Percent-encoding can triple a char (a
/// newline is `%0A`), and URLs get unreliable past ~8k, so this keeps the
/// finished URL comfortably inside that.
pub const BODY_MAX: usize = 2_600;
/// Cap on the title, in chars.
pub const TITLE_MAX: usize = 120;

/// Everything the prefill adds besides the typed message. Plain data so the
/// body builder stays pure and unit-testable.
pub struct Context {
    /// Running build's version (`updates::CURRENT_VERSION`).
    pub version: String,
    /// Running build's short commit (`updates::GIT_SHA`), `"unknown"` outside
    /// a git checkout.
    pub sha: String,
    /// `std::env::consts::OS`.
    pub os: String,
    /// `std::env::consts::ARCH`.
    pub arch: String,
    /// Log file name only — never the absolute path, which carries the user's
    /// account name.
    pub log_name: String,
    /// Tail of the app log, if there is one yet.
    pub log_tail: Option<String>,
}

impl Context {
    /// The running build's context, with the app log read from
    /// `logging::log_path()`.
    pub fn current() -> Context {
        let path = crate::logging::log_path();
        Context {
            version: crate::updates::CURRENT_VERSION.to_string(),
            sha: crate::updates::GIT_SHA.to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            log_name: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "datafactory.log".to_string()),
            log_tail: log_tail(LOG_TAIL_MAX),
        }
    }
}

/// RFC 3986 percent-encoding: everything outside the unreserved set
/// (`A-Z a-z 0-9 - . _ ~`) becomes `%XX`. Multi-byte UTF-8 is encoded byte by
/// byte, so unicode survives the round trip.
pub fn percent_encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0f) as usize] as char);
            }
        }
    }
    out
}

/// Truncate `text` to `max` chars (never mid-character) and mark the cut, so a
/// capped prefill still says it was capped.
pub fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push_str(" … (truncated)");
    out
}

/// Last `max` chars of `text`, cut forward to a line boundary so the form never
/// shows half a line. Pure, so it is testable without a log file on disk.
pub fn tail_of(text: &str, max: usize) -> String {
    let text = text.trim_end();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let tail: String = chars[chars.len() - max..].iter().collect();
    match tail.find('\n') {
        Some(i) => tail[i + 1..].to_string(),
        // one very long line: better a long line than nothing
        None => tail,
    }
}

/// Tail of the app log, or `None` when there is no log yet.
pub fn log_tail(max: usize) -> Option<String> {
    let text = std::fs::read_to_string(crate::logging::log_path()).ok()?;
    let tail = tail_of(&text, max);
    if tail.trim().is_empty() {
        None
    } else {
        Some(tail)
    }
}

/// The form body: the typed message (or, with no message, a two-line scaffold
/// to fill in on GitHub), then the context block. Capped as a whole with
/// `BODY_MAX`.
pub fn body(message: &str, ctx: &Context) -> String {
    let message = message.trim();
    let mut out = if message.is_empty() {
        "What happened:\n\n\nWhat I expected:\n".to_string()
    } else {
        cap(message, MESSAGE_MAX)
    };
    out.push_str("\n\n---\n");
    out.push_str(&format!(
        "DataFactory {} ({}) — {}/{}\n",
        ctx.version, ctx.sha, ctx.os, ctx.arch
    ));
    if let Some(tail) = ctx.log_tail.as_deref() {
        let tail = tail.trim_end();
        if !tail.is_empty() {
            out.push_str(&format!(
                "\nLast app log lines ({}):\n```\n{}\n```\n",
                ctx.log_name,
                cap(tail, LOG_TAIL_MAX)
            ));
        }
    }
    cap(&out, BODY_MAX)
}

/// The GitHub "new issue" URL with title, body, and label pre-filled. Title and
/// body are capped first, then percent-encoded, so spaces, newlines, `#`, `&`,
/// `?`, and unicode all survive.
pub fn issue_url(title: &str, body: &str) -> String {
    format!(
        "{ISSUES_NEW}?title={}&body={}&labels={}",
        percent_encode(&cap(title, TITLE_MAX)),
        percent_encode(&cap(body, BODY_MAX)),
        percent_encode(LABEL)
    )
}

/// Open the pre-filled form for `message` (may be empty) in the user's browser.
/// Reports what happened; the app never creates the issue itself.
pub fn open_issue(message: &str) -> Result<(), String> {
    let ctx = Context::current();
    let url = issue_url("", &body(message, &ctx));
    open_url(&url)
}

/// Open `url` in the user's default browser.
fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return open_url_windows(url);
    #[cfg(not(target_os = "windows"))]
    return open_url_unix(url);
}

/// Windows: `cmd /C start "" <url>` — the empty argument is `start`'s window
/// title.
///
/// The URL goes through `raw_arg` **quoted**, not through `arg`: the `&`
/// between query parameters is a command separator to `cmd`, so an unquoted
/// URL would split into three commands (`…?title=`, `body=`, `labels=`).
/// `arg` cannot help — Rust only quotes an argument that contains a space or a
/// tab and escapes inner quotes as `\"`, which cmd does not understand.
#[cfg(target_os = "windows")]
fn open_url_windows(url: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    Command::new("cmd")
        .args(["/C", "start", ""])
        .raw_arg(format!("\"{url}\""))
        // CREATE_NO_WINDOW: the binary is a GUI-subsystem exe, so a console
        // must not flash up for the split second the launcher runs.
        .creation_flags(0x0800_0000)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("open browser (cmd /C start): {e}"))
}

/// macOS: `open <url>`; Linux and the other unices: `xdg-open <url>`. Both take
/// the URL as one argv element — no shell, so the query string is untouched.
#[cfg(not(target_os = "windows"))]
fn open_url_unix(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(target_os = "macos"))]
    let opener = "xdg-open";
    Command::new(opener)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("open browser ({opener}): {e}"))
}

/* ---------- tests ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(log_tail: Option<&str>) -> Context {
        Context {
            version: "0.1.4".to_string(),
            sha: "abc1234".to_string(),
            os: "windows".to_string(),
            arch: "x86_64".to_string(),
            log_name: "datafactory.log".to_string(),
            log_tail: log_tail.map(|t| t.to_string()),
        }
    }

    #[test]
    fn percent_encode_leaves_only_unreserved_characters_alone() {
        assert_eq!(percent_encode("aZ09-._~"), "aZ09-._~");
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("a\nb\r\n"), "a%0Ab%0D%0A");
        assert_eq!(percent_encode("#&?=+/%"), "%23%26%3F%3D%2B%2F%25");
        // commas and quotes appear in prose and in the log
        assert_eq!(percent_encode("a, \"b\""), "a%2C%20%22b%22");
    }

    #[test]
    fn percent_encode_handles_unicode_byte_by_byte() {
        assert_eq!(percent_encode("é"), "%C3%A9");
        assert_eq!(percent_encode("→"), "%E2%86%92");
        assert_eq!(percent_encode("日本"), "%E6%97%A5%E6%9C%AC");
        assert_eq!(percent_encode("🙂"), "%F0%9F%99%82");
    }

    #[test]
    fn cap_keeps_short_text_verbatim() {
        assert_eq!(cap("short", 10), "short");
        assert_eq!(cap("", 0), "");
        // exactly at the cap: no marker
        assert_eq!(cap("abcd", 4), "abcd");
    }

    #[test]
    fn cap_truncates_on_character_boundaries_and_says_so() {
        let long = "é".repeat(50);
        let capped = cap(&long, 10);
        assert_eq!(capped.chars().filter(|c| *c == 'é').count(), 10);
        assert!(capped.ends_with("… (truncated)"), "{capped}");
        // a multi-byte char straddling the cap must not be split or panic
        assert_eq!(cap("日本語テキスト", 1), "日 … (truncated)");
    }

    #[test]
    fn tail_of_keeps_the_last_lines_and_drops_the_partial_first_one() {
        assert_eq!(tail_of("l1\nl2\nl3\n", 100), "l1\nl2\nl3");
        // 8 chars total, last 5 are "l2\nl3" -> cut forward to "l3"
        assert_eq!(tail_of("l1\nl2\nl3", 5), "l3");
        // no newline in the window: keep the window
        assert_eq!(tail_of("abcdefgh", 3), "fgh");
        assert_eq!(tail_of("   \n  \n", 100), "");
    }

    #[test]
    fn body_without_a_message_offers_a_scaffold() {
        let b = body("   ", &ctx(None));
        assert!(b.starts_with("What happened:"), "{b}");
        assert!(b.contains("What I expected:"));
        assert!(b.contains("DataFactory 0.1.4 (abc1234) — windows/x86_64"), "{b}");
        // no log tail, no fenced block
        assert!(!b.contains("```"), "{b}");
    }

    #[test]
    fn body_carries_message_version_platform_and_log_tail() {
        let log = "[2026-12-04 10:00:00] datafactory started (pid 42)\n[2026-12-04 10:00:01] PANIC at app/src/ui.rs:1: boom";
        let b = body("the stage froze\nwhen I hit Run", &ctx(Some(log)));
        assert!(b.starts_with("the stage froze\nwhen I hit Run\n\n---\n"), "{b}");
        assert!(b.contains("DataFactory 0.1.4 (abc1234) — windows/x86_64"));
        assert!(b.contains("Last app log lines (datafactory.log):"));
        assert!(b.contains("```\n[2026-12-04 10:00:00] datafactory started (pid 42)\n"), "{b}");
        assert!(b.trim_end().ends_with("```"), "{b}");
    }

    #[test]
    fn body_stays_within_the_body_cap_and_says_when_it_was_cut() {
        let b = body(&"x".repeat(MESSAGE_MAX * 3), &ctx(None));
        assert!(b.chars().count() <= BODY_MAX + " … (truncated)".chars().count());
        assert!(b.contains("… (truncated)"), "long message must say it was capped");
        // the context block still made it in: only the message was cut
        assert!(b.contains("DataFactory 0.1.4 (abc1234) — windows/x86_64"), "{b}");
    }

    #[test]
    fn issue_url_has_the_documented_shape_with_the_label() {
        let url = issue_url("a title", "body with space");
        assert!(url.starts_with(ISSUES_NEW), "{url}");
        assert!(url.starts_with(&format!("{ISSUES_NEW}?title=a%20title&body=body%20with%20space&labels=")), "{url}");
        assert!(url.ends_with("&labels=desktop-app-feedback"), "{url}");
        // the label is what files the issue under the right filter
        assert!(url.contains("labels=desktop-app-feedback"));
    }

    #[test]
    fn issue_url_encodes_every_parameter_separator_inside_the_values() {
        let url = issue_url("#1 crash & burn?", "line\nbreak # & ? unicode é");
        let query = url.strip_prefix(&format!("{ISSUES_NEW}?")).unwrap();
        // exactly two raw `&` (the separators) and one raw `?` (before body-less
        // text is impossible: title already encodes its own)
        assert_eq!(query.matches('&').count(), 2, "{url}");
        assert_eq!(query.matches('?').count(), 0, "{url}");
        assert!(!query.contains(' '), "{url}");
        assert!(!query.contains('\n'), "{url}");
        assert!(!query.contains('#'), "{url}");
        assert!(query.starts_with("title=%231%20crash%20%26%20burn%3F&body=line%0Abreak"), "{url}");
        assert!(query.contains("%23%20%26%20%3F%20unicode%20%C3%A9"), "{url}");
    }

    #[test]
    fn issue_url_caps_a_huge_body_so_the_url_stays_openable() {
        let big = "y".repeat(50_000);
        let url = issue_url("t", &big);
        // capped body (%2E char per byte) + fixed prefix: still far under 8k
        assert!(url.len() < 8_000, "url is {} bytes", url.len());
        // " … (truncated)" percent-encoded
        assert!(url.contains("%E2%80%A6%20%28truncated%29"), "cap marker missing");
    }

    #[test]
    fn issue_url_keeps_an_empty_title_parameter() {
        let url = issue_url("", "hi");
        assert!(url.starts_with(&format!("{ISSUES_NEW}?title=&body=hi&labels=")), "{url}");
    }
}
