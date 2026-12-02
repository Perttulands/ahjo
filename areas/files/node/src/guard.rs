//! Guards: programs the node asks before an agent's command creates or
//! replaces a path, so the checks an agent's own harness runs on its file
//! tools (a PreToolUse hook such as doc-guard) hold for Ahjo's file
//! commands too. No client hook sees an MCP tool, and a remote connector has
//! no hooks, so the node is where they can hold.
//!
//! Each guard is run with one JSON object on stdin, shaped as a harness's
//! PreToolUse hook gets a write: `{"session_id": "ahjo", "cwd": <the
//! target's folder>, "hook_event_name": "PreToolUse", "tool_name": "Write",
//! "tool_input": {"file_path": <the target>}}`. Printing nothing, or a
//! decision other than deny, lets the write go on; printing
//! `{"hookSpecificOutput": {"permissionDecision": "deny",
//! "permissionDecisionReason": <text>}}` pauses it, and the agent reads the
//! text. The guard keeps its own state: doc-guard lets the same write
//! through the second time. A guard that cannot run, fails, takes too long
//! or prints anything else stops the write, so a broken guard never lets
//! everything through unseen.

use ahjo_core::Error;
use ahjo_files_contract::{GUARD_FAILED, GUARD_PAUSED};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long one guard may take to answer.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The session a guard is told the call came from: the same for every
/// call, so a guard's "the same call again" means the same write again.
const SESSION: &str = "ahjo";

/// The guard programs the config names, in order.
#[derive(Default)]
pub struct Guards {
    programs: Vec<PathBuf>,
}

impl Guards {
    pub fn new(programs: Vec<PathBuf>) -> Guards {
        Guards { programs }
    }

    /// Asks every guard about a write to `target`, an absolute path; the
    /// first that pauses it or fails answers.
    pub fn check(&self, target: &Path) -> Result<(), Error> {
        if self.programs.is_empty() {
            return Ok(());
        }
        let payload = json!({
            "session_id": SESSION,
            "cwd": target.parent().unwrap_or(target),
            "hook_event_name": "PreToolUse",
            "tool_name": "Write",
            "tool_input": { "file_path": target },
        })
        .to_string();
        for program in &self.programs {
            ask(program, &payload, target)?;
        }
        Ok(())
    }
}

fn ask(program: &Path, payload: &str, target: &Path) -> Result<(), Error> {
    let failed = |why: String| {
        Error::new(
            GUARD_FAILED,
            format!(
                "the guard {} {why}, so nothing was written to {}; the node's [files] guards \
                 names it",
                program.display(),
                target.display()
            ),
        )
    };
    let mut child = Command::new(program)
        .current_dir(target.parent().unwrap_or(target))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| failed(format!("could not start: {error}")))?;
    let mut stdin = child.stdin.take().expect("piped");
    let payload = payload.to_owned();
    // Written beside the reads, so a guard that answers before reading
    // never blocks the question.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(payload.as_bytes());
    });
    let reader = |mut from: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = from.read_to_end(&mut bytes);
            bytes
        })
    };
    let out = reader(Box::new(child.stdout.take().expect("piped")));
    let err = reader(Box::new(child.stderr.take().expect("piped")));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed(format!(
                    "gave no answer in {} seconds",
                    TIMEOUT.as_secs()
                )));
            }
            Err(error) => return Err(failed(format!("could not be waited for: {error}"))),
        }
    };
    let _ = writer.join();
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if !status.success() {
        let said = String::from_utf8_lossy(&err);
        return Err(failed(format!("exited with {status}: {}", said.trim())));
    }
    let out = String::from_utf8_lossy(&out);
    let out = out.trim();
    if out.is_empty() {
        return Ok(());
    }
    let answer: Value = serde_json::from_str(out)
        .map_err(|_| failed(format!("answered what is not a hook's JSON: {out}")))?;
    let decision = &answer["hookSpecificOutput"];
    match decision["permissionDecision"].as_str() {
        Some("deny" | "ask") => {
            let reason = decision["permissionDecisionReason"]
                .as_str()
                .unwrap_or("it gave no reason");
            Err(Error::new(
                GUARD_PAUSED,
                format!(
                    "The guard {} paused this write; nothing was written. It says:\n{reason}\n\
                     Repeating the same call goes through if the guard allows it then.",
                    program.display()
                ),
            ))
        }
        Some(_) => Ok(()),
        None => Err(failed(format!(
            "answered without a permissionDecision: {out}"
        ))),
    }
}
