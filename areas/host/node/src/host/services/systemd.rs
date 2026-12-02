//! What a component is doing, starting or stopping it and reading its log,
//! through systemd directly: `systemctl --user` and `journalctl --user` for
//! the user's own units (through `sudo -n -u` for another user's),
//! `systemctl show` and `journalctl` for a system unit, and a loopback
//! request for an HTTP probe. As CHROTE's controller does. The timers
//! (`super::super::timers`) call systemd the same way, through [`call`]
//! and [`read`].

use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use ahjo_host_contract::{Component as State, LogLine};

use super::catalog::Component;

/// The most a systemctl call may take.
pub const SYSTEMCTL: Duration = Duration::from_secs(15);
/// The most an HTTP probe may take.
const PROBE: Duration = Duration::from_secs(2);

/// The most log lines one read gives back.
pub const LOG_MOST: usize = 200;

/// What `systemctl show` is asked for.
const PROPS: &str = "--property=LoadState,ActiveState,SubState,NRestarts,\
                     ActiveEnterTimestampMonotonic,InactiveEnterTimestampMonotonic";

/// Whose systemd a call goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Manager<'a> {
    /// The system's: the program as it is.
    System,
    /// The manager of the user this node runs as.
    Own,
    /// A named user's manager, through `sudo -n -u` when it is not this
    /// node's user.
    User(&'a str),
}

/// `program` (`systemctl`, `journalctl` or another that takes `--user`)
/// with `args`, for `manager`.
pub(crate) fn call(manager: Manager, program: &str, args: &[&str]) -> Result<Command, String> {
    let mut c = match manager {
        Manager::System => {
            let mut c = Command::new(program);
            c.args(args);
            c
        }
        Manager::Own | Manager::User(_) => {
            let uid = match manager {
                Manager::User(user) => uid_of(user).ok_or_else(|| format!("no user {user}"))?,
                _ => own_uid(),
            };
            let env = [
                format!("XDG_RUNTIME_DIR=/run/user/{uid}"),
                format!("DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus"),
            ];
            let mut c = match manager {
                Manager::User(user) if uid != own_uid() => {
                    let mut c = Command::new("sudo");
                    c.args(["-n", "-u", user, "env"]);
                    c
                }
                _ => Command::new("env"),
            };
            c.args(env).args([program, "--user"]).args(args);
            c
        }
    };
    // A call that outlives its deadline is killed with the wait for it,
    // so hung calls never pile up behind the node.
    c.kill_on_drop(true).stdin(Stdio::null());
    Ok(c)
}

/// `program` (`systemctl` or `journalctl`) for this component, as its
/// user's manager or the system's, with `args`.
fn command(component: &Component, program: &str, args: &[&str]) -> Result<Command, String> {
    let (manager, unit) = match component {
        Component::System { unit } => (Manager::System, unit),
        Component::User { user, unit } => (Manager::User(user), unit),
        Component::Http { .. } => return Err("an HTTP probe is not a unit".into()),
    };
    let mut c = call(manager, program, args)?;
    if program == "journalctl" {
        c.arg("-u");
    }
    c.arg(unit);
    Ok(c)
}

/// What `c` (running `program`) printed within `within`: its standard
/// output and its standard error. A failure is the program's own words,
/// or how it ended.
pub(crate) async fn read(
    mut c: Command,
    program: &str,
    within: Duration,
) -> Result<(String, String), String> {
    let out = tokio::time::timeout(within, c.output())
        .await
        .map_err(|_| format!("{program} gave no answer in {} s", within.as_secs()))?
        .map_err(|e| format!("{program}: {e}"))?;
    let words = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        return Err(if words.is_empty() {
            format!("{program} {}", out.status)
        } else {
            words.chars().take(500).collect()
        });
    }
    Ok((String::from_utf8_lossy(&out.stdout).into_owned(), words))
}

/// What the component is doing, as systemd says.
pub async fn state(component: &Component) -> State {
    let unit = match component {
        Component::Http { url } => {
            return State {
                unit: url.clone(),
                state: probe(url).await.into(),
                ..State::default()
            };
        }
        Component::User { unit, .. } | Component::System { unit } => unit.clone(),
    };
    let unknown = State {
        unit: unit.clone(),
        state: "unknown".into(),
        ..State::default()
    };
    let Ok(mut c) = command(component, "systemctl", &["show", PROPS]) else {
        return unknown;
    };
    let out = tokio::time::timeout(SYSTEMCTL, c.output()).await;
    match out {
        Ok(Ok(o)) if o.status.success() => State {
            unit,
            ..shown(
                &String::from_utf8_lossy(&o.stdout),
                now_ms(),
                monotonic_us(),
            )
        },
        _ => unknown,
    }
}

/// Reads `systemctl show`'s answer, at `now` (Unix ms) and `clock` (the
/// monotonic clock, µs, which systemd's `…Monotonic` times count in).
pub fn shown(show: &str, now: u64, clock: u64) -> State {
    let field = |name: &str| {
        show.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or("")
    };
    // Not loaded: systemd's word for why (`not-found`, `masked`) is the
    // finer word, so the app can say there is no such unit.
    let load = field("LoadState");
    if load != "loaded" {
        return State {
            state: "unknown".into(),
            sub: load.to_owned(),
            ..State::default()
        };
    }
    let sub = field("SubState").to_owned();
    let state = match (field("ActiveState"), sub.as_str()) {
        // Dead and waiting to be started again: a crash loop, not a start.
        ("activating", "auto-restart") => "failed",
        ("active", _) => "active",
        ("inactive", _) => "inactive",
        ("failed", _) => "failed",
        ("activating", _) => "activating",
        ("deactivating", _) => "deactivating",
        ("reloading", _) => "reloading",
        _ => "unknown",
    };
    let entered = if matches!(state, "active" | "activating" | "reloading") {
        "ActiveEnterTimestampMonotonic"
    } else {
        "InactiveEnterTimestampMonotonic"
    };
    let since = field(entered)
        .parse::<u64>()
        .ok()
        .filter(|us| *us > 0 && *us <= clock)
        .map(|us| now.saturating_sub((clock - us) / 1000));
    State {
        unit: String::new(),
        state: state.into(),
        sub,
        since,
        restarts: field("NRestarts").parse().unwrap_or(0),
    }
}

/// The last `lines` lines `component` logged, oldest first.
pub async fn log(component: &Component, lines: usize) -> Result<Vec<LogLine>, String> {
    let n = lines.min(LOG_MOST).to_string();
    let args = ["-n", n.as_str(), "-o", "json", "--no-pager", "-q"];
    let c = command(component, "journalctl", &args)?;
    let (out, _) = read(c, "journalctl", SYSTEMCTL).await?;
    Ok(out.lines().filter_map(journal_line).collect())
}

/// One `journalctl -o json` entry: its time, message and priority. A
/// message journald keeps as bytes is read as text. A line is an error at
/// priority `err` or worse, or when it says so itself: most services write
/// their errors to standard output, which journald keeps at `info`.
pub fn journal_line(json: &str) -> Option<LogLine> {
    let entry: serde_json::Value = serde_json::from_str(json).ok()?;
    let at = entry["__REALTIME_TIMESTAMP"]
        .as_str()?
        .parse::<u64>()
        .ok()?
        / 1000;
    let text = match &entry["MESSAGE"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(bytes) => {
            let bytes: Vec<u8> = bytes
                .iter()
                .filter_map(|b| b.as_u64())
                .map(|b| b as u8)
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        _ => return None,
    };
    let priority = entry["PRIORITY"]
        .as_str()
        .and_then(|p| p.parse::<u8>().ok());
    let text = text.trim_end().to_owned();
    Some(LogLine {
        at,
        error: priority.is_some_and(|p| p <= 3) || reads_as_error(&text),
        text,
    })
}

/// A line that names itself an error: its first word (after any time or
/// bracket a logger puts first) is error, fatal, panic or critical, or it
/// starts a Python traceback or a Rust panic.
fn reads_as_error(text: &str) -> bool {
    const WORDS: [&str; 7] = [
        "error",
        "err",
        "fatal",
        "panic",
        "critical",
        "crit",
        "exception",
    ];
    if text.starts_with("Traceback (most recent call last)") || text.contains("panicked at") {
        return true;
    }
    text.split(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | ':' | '|' | '='))
        .filter(|w| !w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit()))
        .take(3)
        .any(|w| WORDS.contains(&w.to_ascii_lowercase().as_str()))
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The monotonic clock systemd's `…Monotonic` times count, in µs.
#[cfg(unix)]
fn monotonic_us() -> u64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: `t` is valid for writing.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) } != 0 {
        return 0;
    }
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}

#[cfg(not(unix))]
fn monotonic_us() -> u64 {
    0
}

/// Why a unit did not do as told.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// systemd said no, in its own words.
    Failed(String),
    /// No answer within the deadline. systemctl is gone, but the job it
    /// handed systemd may still finish: only a later read can tell.
    Unconfirmed(String),
}

/// Starts or stops one unit within `within`. The failure is systemctl's
/// own words.
pub async fn act(component: &Component, verb: &str, within: Duration) -> Result<(), Refusal> {
    let mut c = command(component, "systemctl", &[verb]).map_err(Refusal::Failed)?;
    let out = tokio::time::timeout(within, c.output())
        .await
        .map_err(|_| {
            Refusal::Unconfirmed(format!(
                "systemctl {verb} gave no answer in {} s; systemd may still finish it",
                within.as_secs()
            ))
        })?
        .map_err(|e| Refusal::Failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let words = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(Refusal::Failed(if words.is_empty() {
        "service command failed".into()
    } else {
        words.chars().take(500).collect()
    }))
}

/// Any answer at all is up, an error page included; no answer is down.
async fn probe(url: &str) -> &'static str {
    let Some(rest) = url.strip_prefix("http://") else {
        return "inactive";
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let ask = async {
        let mut s = tokio::net::TcpStream::connect(host).await.ok()?;
        let req = format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        s.write_all(req.as_bytes()).await.ok()?;
        let mut head = [0u8; 5];
        s.read_exact(&mut head).await.ok()?;
        (&head == b"HTTP/").then_some(())
    };
    match tokio::time::timeout(PROBE, ask).await {
        Ok(Some(())) => "active",
        _ => "inactive",
    }
}

#[cfg(unix)]
fn own_uid() -> u32 {
    // SAFETY: getuid cannot fail and touches no memory.
    unsafe { libc::getuid() }
}

#[cfg(unix)]
fn uid_of(user: &str) -> Option<u32> {
    let name = std::ffi::CString::new(user).ok()?;
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is to memory owned here, sized as given.
    let rc = unsafe {
        libc::getpwnam_r(
            name.as_ptr(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut found,
        )
    };
    (rc == 0 && !found.is_null()).then_some(pwd.pw_uid)
}

#[cfg(not(unix))]
fn own_uid() -> u32 {
    0
}

#[cfg(not(unix))]
fn uid_of(_: &str) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(show: &str) -> String {
        shown(show, 0, 0).state
    }

    #[test]
    fn reads_systemds_words() {
        assert_eq!(state("LoadState=loaded\nActiveState=active\n"), "active");
        assert_eq!(state("ActiveState=failed\nLoadState=loaded"), "failed");
        assert_eq!(
            state("LoadState=not-found\nActiveState=inactive"),
            "unknown",
            "a unit systemd does not know is unknown, not stopped"
        );
        assert_eq!(
            shown("LoadState=not-found\nActiveState=inactive", 0, 0).sub,
            "not-found",
            "and says why"
        );
        assert_eq!(
            state("LoadState=loaded\nActiveState=maintenance"),
            "unknown"
        );
        assert_eq!(
            state("LoadState=loaded\nActiveState=activating\nSubState=auto-restart"),
            "failed",
            "waiting to be restarted after dying is failing"
        );
    }

    #[test]
    fn says_since_when_and_how_often_systemd_restarted_it() {
        // The clock at 100 s, the unit active since 40 s: a minute ago.
        let show = "LoadState=loaded\nActiveState=active\nSubState=running\nNRestarts=3\n\
                    ActiveEnterTimestampMonotonic=40000000\nInactiveEnterTimestampMonotonic=1";
        let s = shown(show, 1_000_000, 100_000_000);
        assert_eq!(
            (s.sub.as_str(), s.since, s.restarts),
            ("running", Some(940_000), 3)
        );
        let never = "LoadState=loaded\nActiveState=inactive\nInactiveEnterTimestampMonotonic=0";
        assert_eq!(shown(never, 1_000_000, 100_000_000).since, None);
    }

    #[test]
    fn reads_journal_entries_as_text_bytes_or_not_at_all() {
        let line = journal_line(
            r#"{"__REALTIME_TIMESTAMP":"1700000000123456","MESSAGE":"listening on :80  ","PRIORITY":"6"}"#,
        )
        .unwrap();
        assert_eq!(
            (line.at, line.text.as_str(), line.error),
            (1_700_000_000_123, "listening on :80", false)
        );
        let bytes =
            journal_line(r#"{"__REALTIME_TIMESTAMP":"1000","MESSAGE":[104,105],"PRIORITY":"3"}"#)
                .unwrap();
        assert_eq!((bytes.text.as_str(), bytes.error), ("hi", true));
        assert_eq!(
            journal_line(r#"{"__REALTIME_TIMESTAMP":"1000","MESSAGE":null}"#),
            None
        );
        assert_eq!(journal_line("not json"), None);
    }

    #[test]
    fn a_line_that_says_it_is_an_error_is_one_at_any_priority() {
        let at = |m: &str| {
            journal_line(&format!(
                r#"{{"__REALTIME_TIMESTAMP":"1000","MESSAGE":"{m}","PRIORITY":"6"}}"#
            ))
            .unwrap()
            .error
        };
        assert!(at("error: upstream timed out after 30 s"));
        assert!(at("2026-11-17 10:00:01 [ERROR] db: refused"));
        assert!(at("level=error msg=refused"));
        assert!(at("Traceback (most recent call last):"));
        assert!(at("thread 'main' panicked at src/main.rs:3:5"));
        assert!(!at("tick 3: queue empty"));
        assert!(!at("retrying after 0 errors"));
        assert!(!at("GET /errors 200"));
    }
}
