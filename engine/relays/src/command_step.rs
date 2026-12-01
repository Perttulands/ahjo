//! A command step: one command line and no seat. The command runs as
//! `sh -c '<command>'` in the step's folder, in a process group of its own,
//! with the relay's inputs as environment variables of their names (and
//! `issue`, the run's issue, unless an input takes that name) and the text
//! routed to the step on stdin. Inputs are never written into the command
//! line, so no value is read as shell code.
//!
//! What it printed and how it exited are the step's output, the same text
//! on every output port: stdout, then stderr after a `stderr:` line, then
//! a last line `exit code: N` (128 + the signal when a signal ended it),
//! which a code gate's `exit_code` check reads. Each stream keeps its first
//! and last [`STDOUT_KEPT`] or [`STDERR_KEPT`] bytes, with a line saying
//! how much was cut between them, and `command_ended` records the sizes and
//! that it was cut.
//!
//! The command ends the attempt early only when Ahjo stops it: at its
//! timeout (the step fails, `command_timed_out`), when a Limit card runs
//! out, when the run is aborted and when the node shuts down. Ahjo then
//! signals the whole process group, TERM and, after [`GRACE`], KILL. A
//! command never outlives the node: a stop kills it, and on Linux a crash
//! of the node kills it too (the parent-death signal). A command a stop or
//! crash cut short does not run again by itself, for it may have done half
//! of something, such as posting: the run blocks until a person resumes
//! it, which runs the command again as a new attempt ([`cut_short`]).

use crate::coordinator::Control;
use crate::run_worker::{append_live, event};
use crate::{Coordinator, RunEvent, StepExecution, StepResult};
use ahjo_relay_model::{Relay, RunInput, Step};
use serde_json::{Map, Value, json};
use std::io::{self, Read};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// How much of stdout a command step's output keeps: its first and last
/// halves.
pub(crate) const STDOUT_KEPT: usize = 16 << 10;
/// How much of stderr it keeps, the same way.
pub(crate) const STDERR_KEPT: usize = 8 << 10;
/// The prefix of the output's last line.
const EXIT_LINE: &str = "exit code: ";
/// How long a stopped command has between TERM and KILL.
const GRACE: Duration = Duration::from_secs(2);
/// How long a command that exited may leave its output open: longer, and
/// what it left running in its group is killed.
const PIPE_GRACE: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(20);

/// The exit code a command step's output ends with, or `None` for text
/// that does not end with one.
pub(crate) fn exit_code(output: &str) -> Option<i64> {
    output
        .rsplit('\n')
        .next()?
        .strip_prefix(EXIT_LINE)?
        .parse()
        .ok()
}

/// Why Ahjo stopped a command before it ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Timeout,
    Limit,
    Abort,
    Shutdown,
}

impl Stop {
    fn word(self) -> &'static str {
        match self {
            Stop::Timeout => "timeout",
            Stop::Limit => "limit",
            Stop::Abort => "abort",
            Stop::Shutdown => "shutdown",
        }
    }
}

/// One output stream: its first and last bytes and how many it had.
#[derive(Default)]
struct Kept {
    keep: usize,
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    total: u64,
}

impl Kept {
    fn new(keep: usize) -> Self {
        Self {
            keep,
            ..Self::default()
        }
    }

    fn push(&mut self, mut bytes: &[u8]) {
        self.total += bytes.len() as u64;
        let half = self.keep / 2;
        let room = half.saturating_sub(self.head.len());
        let (head, rest) = bytes.split_at(room.min(bytes.len()));
        self.head.extend_from_slice(head);
        bytes = rest;
        let tail = self.keep - half;
        if bytes.len() >= tail {
            self.tail.clear();
            bytes = &bytes[bytes.len() - tail..];
        }
        let over = (self.tail.len() + bytes.len()).saturating_sub(tail);
        self.tail.drain(..over);
        self.tail.extend(bytes);
    }

    fn cut(&self) -> u64 {
        self.total - (self.head.len() + self.tail.len()) as u64
    }

    fn text(&self) -> String {
        let head = String::from_utf8_lossy(&self.head);
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        let tail = String::from_utf8_lossy(&tail);
        match self.cut() {
            0 => format!("{head}{tail}"),
            cut => {
                let open = if head.ends_with('\n') { "" } else { "\n" };
                format!("{head}{open}[ahjo cut {cut} bytes here]\n{tail}")
            }
        }
    }
}

/// What a command printed: stdout, then stderr after a `stderr:` line,
/// each ending its last line.
fn printed(stdout: &str, stderr: &str) -> String {
    let mut text = String::from(stdout);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if !stderr.is_empty() {
        text.push_str("stderr:\n");
        text.push_str(stderr);
        if !stderr.ends_with('\n') {
            text.push('\n');
        }
    }
    text
}

/// The step's output text: what the command printed, then the exit code
/// on the last line.
fn output_text(stdout: &str, stderr: &str, code: i64) -> String {
    format!("{}{EXIT_LINE}{code}", printed(stdout, stderr))
}

/// How a command ran.
struct Ran {
    stdout: Kept,
    stderr: Kept,
    /// Its exit code, or 128 + the signal that ended it.
    code: i64,
    signal: Option<i32>,
    stopped: Option<Stop>,
}

/// What a command step's command gets in its environment: each supplied
/// input by its name, and `issue` unless an input takes that name.
pub(crate) fn environment(inputs: &[RunInput], issue: &str) -> Vec<(String, String)> {
    let mut env: Vec<_> = inputs
        .iter()
        .map(|input| (input.name.clone(), input.value.clone()))
        .collect();
    if !issue.is_empty()
        && !inputs
            .iter()
            .any(|input| input.name == crate::run_inputs::ISSUE_REFERENCE)
    {
        env.push((crate::run_inputs::ISSUE_REFERENCE.into(), issue.into()));
    }
    env
}

/// Runs the step's command for one attempt and records how it went. The
/// outer error is the ledger's; the inner is the attempt's failure.
pub(crate) fn run(
    c: &Coordinator,
    id: &str,
    control: &Control,
    call: &StepExecution,
    env: &[(String, String)],
) -> io::Result<Result<StepResult, crate::Error>> {
    let step = &call.step;
    let name = if step.title.trim().is_empty() {
        step.id.as_str()
    } else {
        step.title.as_str()
    };
    let timeout = step.command_timeout();
    let started = event(
        "command_started",
        &step.id,
        call.attempt,
        json!({"command":step.command,"timeout_seconds":timeout,"folder":call.cwd}),
    );
    if !append_live(c, id, control, started)? {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "run canceled"));
    }
    let began = Instant::now();
    let ran = execute(call, env, Duration::from_secs(timeout.max(1) as u64));
    let wall_ms = began.elapsed().as_millis() as u64;
    let ran = match ran {
        Ok(ran) => ran,
        Err(error) => {
            let message = format!("step {name:?} could not start its command: {error}");
            let ended = event(
                "command_ended",
                &step.id,
                call.attempt,
                json!({"error":message,"wall_ms":wall_ms}),
            );
            append_live(c, id, control, ended)?;
            return Ok(Err(crate::Error::new("command_failed_to_start", message)));
        }
    };
    let (stdout, stderr) = (ran.stdout.text(), ran.stderr.text());
    let truncated = ran.stdout.cut() > 0 || ran.stderr.cut() > 0;
    let mut data =
        json!({"stdout_bytes":ran.stdout.total,"stderr_bytes":ran.stderr.total,"wall_ms":wall_ms});
    if truncated {
        data["truncated"] = true.into();
    }
    if let Some(signal) = ran.signal {
        data["signal"] = signal.into();
    }
    match ran.stopped {
        None => data["exit_code"] = ran.code.into(),
        Some(stop) => {
            data["stopped"] = stop.word().into();
            // What it printed before it was stopped; no output carries it.
            data["output"] = printed(&stdout, &stderr).into();
        }
    }
    let ended = event("command_ended", &step.id, call.attempt, data);
    if !append_live(c, id, control, ended)? {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "run canceled"));
    }
    match ran.stopped {
        None => {}
        Some(Stop::Timeout) => {
            return Ok(Err(crate::Error::new(
                "command_timed_out",
                format!(
                    "step {name:?} ran its command past its {timeout} s timeout; Ahjo stopped it and what it started. Raise timeout_seconds or fix the command, then resume to run it again"
                ),
            )));
        }
        // The caller names the limit, the abort or the shutdown.
        Some(stop) => {
            return Ok(Err(crate::Error::new(
                "command_stopped",
                format!("step {name:?}'s command was stopped ({})", stop.word()),
            )));
        }
    }
    let text = output_text(&stdout, &stderr, ran.code);
    let outputs: Map<String, Value> = step
        .outputs
        .iter()
        .map(|port| (port.id.clone(), json!({"text":text})))
        .collect();
    Ok(Ok(StepResult {
        status: "done".into(),
        text,
        outputs,
    }))
}

/// Reads one stream into `kept` until it closes, then says so.
fn drain(mut from: impl Read + Send + 'static, kept: Arc<Mutex<Kept>>) -> mpsc::Receiver<()> {
    let (done, closed) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => kept.lock().unwrap().push(&buffer[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let _ = done.send(());
    });
    closed
}

#[cfg(unix)]
fn execute(call: &StepExecution, env: &[(String, String)], timeout: Duration) -> io::Result<Ran> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;

    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(&call.step.command)
        .current_dir(&call.cwd)
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async-signal-safe and touches only the child.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let group = child.id() as libc::pid_t;
    let stdout = Arc::new(Mutex::new(Kept::new(STDOUT_KEPT)));
    let stderr = Arc::new(Mutex::new(Kept::new(STDERR_KEPT)));
    let closed = [
        drain(child.stdout.take().expect("piped"), stdout.clone()),
        drain(child.stderr.take().expect("piped"), stderr.clone()),
    ];
    let mut input = child.stdin.take().expect("piped");
    let text = call.input_text.clone();
    // A command that never reads its stdin closes it unread.
    std::thread::spawn(move || {
        use std::io::Write;
        let _ = input.write_all(text.as_bytes());
    });
    let deadline = Instant::now() + timeout;
    let mut stopped = None;
    while !exited(group)? {
        stopped = if call.canceled.load(Ordering::Acquire) {
            Some(Stop::Abort)
        } else if call.stopping.load(Ordering::Acquire) {
            Some(Stop::Shutdown)
        } else if call.limits.is_spent() {
            Some(Stop::Limit)
        } else if Instant::now() >= deadline {
            Some(Stop::Timeout)
        } else {
            None
        };
        if stopped.is_some() {
            signal_group(group, libc::SIGTERM);
            let grace = Instant::now() + GRACE;
            while !exited(group)? && Instant::now() < grace {
                std::thread::sleep(POLL);
            }
            signal_group(group, libc::SIGKILL);
            break;
        }
        std::thread::sleep(POLL);
    }
    // The group leader is not reaped yet, so its group id still names
    // only what the command started.
    let open_until = Instant::now() + PIPE_GRACE;
    let still_open = |closed: &[mpsc::Receiver<()>; 2], until: Instant| {
        closed.iter().any(|closed| {
            closed
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .is_err()
        })
    };
    if still_open(&closed, open_until) {
        // It left something running that holds its output open.
        signal_group(group, libc::SIGKILL);
        // Something that left the group may still hold it: keep what came.
        let _ = still_open(&closed, Instant::now() + GRACE);
    }
    let status = child.wait()?;
    let signal = status.signal();
    let code = status
        .code()
        .map(i64::from)
        .unwrap_or_else(|| 128 + i64::from(signal.unwrap_or(0)));
    let take = |kept: &Arc<Mutex<Kept>>| std::mem::take(&mut *kept.lock().unwrap());
    Ok(Ran {
        stdout: take(&stdout),
        stderr: take(&stderr),
        code,
        signal,
        stopped,
    })
}

/// Whether the group's leader has exited, leaving it unreaped.
#[cfg(unix)]
fn exited(pid: libc::pid_t) -> io::Result<bool> {
    // SAFETY: waitid writes only into `info`, which outlives the call.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        if libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.si_pid() != 0)
    }
}

#[cfg(unix)]
fn signal_group(group: libc::pid_t, signal: libc::c_int) {
    // SAFETY: a negative pid signals the group; an empty group is no error
    // worth reporting.
    unsafe {
        libc::kill(-group, signal);
    }
}

#[cfg(not(unix))]
fn execute(_: &StepExecution, _: &[(String, String)], _: Duration) -> io::Result<Ran> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "command steps run only on a Linux or macOS node",
    ))
}

/// The id of the command step a stop or crash of the node cut short, if
/// any: its card is still open and its command started in that attempt.
pub(crate) fn cut_short(relay: &Relay, events: &[RunEvent]) -> Option<String> {
    let replay = crate::run_replay::Replay::read(relay, events);
    replay
        .open
        .values()
        .find(|open| {
            relay.step(&open.card_id).is_some_and(Step::is_command)
                && events.iter().any(|started| {
                    started.kind == "command_started"
                        && started.card_id == open.card_id
                        && started.attempt == open.attempt
                        && started.seq > open.seq
                })
        })
        .map(|open| open.card_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_keeps_its_start_and_end_and_says_what_it_cut() {
        let mut kept = Kept::new(8);
        kept.push(b"abc");
        assert_eq!((kept.text().as_str(), kept.cut()), ("abc", 0));
        kept.push(b"defghij");
        kept.push(b"klmnop");
        assert_eq!(kept.total, 16);
        assert_eq!(kept.cut(), 8);
        assert_eq!(kept.text(), "abcd\n[ahjo cut 8 bytes here]\nmnop");
        let mut long = Kept::new(8);
        long.push(&[b'x'; 100]);
        long.push(b"yz");
        assert_eq!(long.text(), "xxxx\n[ahjo cut 94 bytes here]\nxxyz");
    }

    #[test]
    fn the_output_ends_with_the_exit_code() {
        let text = output_text("UI-CHECK: CLEAN", "warning\n", 0);
        assert_eq!(text, "UI-CHECK: CLEAN\nstderr:\nwarning\nexit code: 0");
        assert_eq!(exit_code(&text), Some(0));
        assert_eq!(exit_code(&output_text("", "", 3)), Some(3));
        assert_eq!(exit_code("exit code: 0\nmore"), None);
    }
}
