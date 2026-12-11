//! What a seat's agent did in one attempt, read from its harness's own
//! conversation where the harness keeps it: the run's ledger names each
//! conversation file a seat's turn was found in (`seat_prompt_consumed`),
//! and the attempt's part of it runs from the seat's first dispatch in the
//! attempt to its first dispatch in a later one. Only a file in the
//! harness's own folder on this node is read, and it is parsed here, so an
//! app on another machine needs only the command.
//!
//! Nothing is copied into the run: a conversation runs to tens of megabytes
//! (pictures, tool output) against a run's few hundred kilobytes, and how
//! long a harness keeps it is the user's harness setting. A file the
//! harness has removed is told as gone, and a line that cannot be read is
//! counted in the answer, not dropped quietly.

use crate::RunEvent;
use crate::TranscriptRoots;
use crate::conversation_story::{self, Story, Window};
use ahjo_relay_model::SeatConversation;
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::{Component, Path},
};

/// How a harness's conversation is told.
type Teller = fn(&[Value], Window, &mut Story);

/// The node a conversation is asked on: its id, and where its harnesses
/// keep their conversations.
pub struct Here<'a> {
    pub node: &'a str,
    pub roots: &'a TranscriptRoots,
}

fn data<'a>(event: &'a RunEvent, key: &str) -> &'a str {
    event.data.get(key).and_then(Value::as_str).unwrap_or("")
}

impl crate::Coordinator {
    /// What seat `seat` (the step's only seat when none is named) did in
    /// attempt `attempt` (its last when none is named) of step `step`.
    pub fn conversation(
        &self,
        run: &str,
        step: &str,
        seat: Option<&str>,
        attempt: Option<i64>,
        here: &Here,
    ) -> Result<SeatConversation, crate::Error> {
        let relay = self.frozen_relay(run).map_err(|error| {
            crate::Error::new("unknown_run", format!("run {run:?}: {}", error.message))
        })?;
        let Some(card) = relay.step(step) else {
            return Err(crate::Error::new(
                "unknown_step",
                format!("run {run} has no step {step:?}"),
            ));
        };
        let seat = match (seat, card.seats.as_slice()) {
            (Some(seat), seats) if seats.iter().any(|s| s.id == seat) => seat.to_owned(),
            (Some(seat), _) => {
                return Err(crate::Error::new(
                    "unknown_seat",
                    format!("step {step:?} has no seat {seat:?}"),
                ));
            }
            (None, [only]) => only.id.clone(),
            (None, []) => {
                return Err(crate::Error::new(
                    "unknown_seat",
                    format!("step {step:?} has no seats: it runs a command"),
                ));
            }
            (None, seats) => {
                let ids: Vec<&str> = seats.iter().map(|s| s.id.as_str()).collect();
                return Err(crate::Error::new(
                    "bad_request",
                    format!("step {step:?} has several seats; name one with seat: {ids:?}"),
                ));
            }
        };
        let events = self.ledger(run).map_err(crate::error::io)?.read()?;
        let of_seat = |e: &&RunEvent| e.card_id == step && e.seat_id == seat;
        let mut attempts: Vec<i64> = events
            .iter()
            .filter(of_seat)
            .filter(|e| e.kind == "seat_dispatch")
            .map(|e| e.attempt.max(1))
            .collect();
        attempts.dedup();
        attempts.sort_unstable();
        attempts.dedup();
        let Some(&last) = attempts.last() else {
            return Err(crate::Error::new(
                "not_found",
                format!("seat {seat:?} of step {step:?} was never sent work in run {run}"),
            ));
        };
        let attempt = attempt.unwrap_or(last);
        if !attempts.contains(&attempt) {
            return Err(crate::Error::new(
                "not_found",
                format!(
                    "seat {seat:?} of step {step:?} sat in attempts {attempts:?} of run {run}, not {attempt}"
                ),
            ));
        }
        let dispatched = |a: i64| {
            events
                .iter()
                .filter(of_seat)
                .find(|e| e.kind == "seat_dispatch" && e.attempt.max(1) == a)
        };
        let first = dispatched(attempt);
        let harness = first.map(|e| data(e, "harness")).unwrap_or("").to_owned();
        // The node the seat's session was made on in this attempt.
        let node = events
            .iter()
            .filter(of_seat)
            .find(|e| e.kind == "seat_created" && e.attempt.max(1) == attempt)
            .map(|e| data(e, "node"))
            .unwrap_or("")
            .to_owned();
        // A harness may stamp its rows to the second, so a row of the
        // dispatch's own second counts.
        let slack = time::Duration::seconds(2);
        let window = Window {
            from: first
                .and_then(|e| conversation_story::parse(&e.timestamp))
                .map(|at| at - slack),
            until: attempts
                .iter()
                .find(|&&a| a > attempt)
                .and_then(|&a| dispatched(a))
                .and_then(|e| conversation_story::parse(&e.timestamp))
                .map(|at| at - slack),
        };
        let mut files: Vec<String> = vec![];
        for event in events.iter().filter(of_seat) {
            let file = data(event, "transcript");
            if event.kind == "seat_prompt_consumed"
                && event.attempt.max(1) == attempt
                && !file.is_empty()
                && !files.iter().any(|f| f == file)
            {
                files.push(file.to_owned());
            }
        }
        let mut told = SeatConversation {
            run_id: run.to_owned(),
            step_id: step.to_owned(),
            seat_id: seat,
            attempt,
            attempts,
            harness,
            node,
            files,
            ..SeatConversation::default()
        };
        if told.files.is_empty() {
            told.missing =
                "The agent never took its brief, so no conversation was found for it.".into();
            return Ok(told);
        }
        if !told.node.is_empty() && told.node != here.node {
            told.missing = format!(
                "The seat ran on node {}, so its conversation is there; this node reads only its own.",
                told.node
            );
            return Ok(told);
        }
        let (read, folder): (Teller, &Path) = match told.harness.as_str() {
            "claude-code" => (conversation_story::claude, &here.roots.claude),
            "openai-codex" => (conversation_story::codex, &here.roots.codex),
            other => {
                told.missing = format!(
                    "Ahjo tells Claude Code's and Codex's conversations, not {}'s; its file is there to open.",
                    crate::harness_word(other)
                );
                return Ok(told);
            }
        };
        let mut story = Story::told_from(std::env::var("HOME").ok());
        let mut gone = vec![];
        let mut elsewhere = vec![];
        for file in &told.files {
            if !inside(Path::new(file), folder) {
                elsewhere.push(file.as_str());
                continue;
            }
            match rows(Path::new(file)) {
                Ok((rows, skipped)) => {
                    story.skipped += skipped;
                    read(&rows, window, &mut story)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => gone.push(file.as_str()),
                Err(error) => {
                    return Err(crate::Error::new(
                        "io",
                        format!("reading the conversation {file}: {error}"),
                    ));
                }
            }
        }
        let mut missing = vec![];
        if !elsewhere.is_empty() {
            missing.push(format!(
                "{} is not in {}'s own folder ({}), so it is not read.",
                elsewhere.join(", "),
                crate::harness_word(&told.harness),
                folder.display()
            ));
        }
        if !gone.is_empty() {
            let whole = gone.len() == told.files.len();
            missing.push(format!(
                "The harness no longer keeps {}this conversation: {} is gone.",
                if whole { "" } else { "part of " },
                gone.join(", ")
            ));
        }
        told.missing = missing.join(" ");
        told.said = story.said;
        told.truncated = story.truncated;
        told.skipped = story.skipped;
        Ok(told)
    }
}

/// Whether `file` is inside `folder`, as written: no `..` steps out.
fn inside(file: &Path, folder: &Path) -> bool {
    !folder.as_os_str().is_empty()
        && file.starts_with(folder)
        && !file.components().any(|c| c == Component::ParentDir)
}

/// A conversation file's rows, and how many of its lines did not read as
/// one. The last line may be one the harness is still writing, so it is
/// not counted.
fn rows(path: &Path) -> io::Result<(Vec<Value>, u32)> {
    let mut input = BufReader::new(fs::File::open(path)?);
    let mut line = Vec::new();
    let mut rows = Vec::new();
    let mut bad = 0;
    let mut last_bad = false;
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice(&line) {
            Ok(row) => {
                rows.push(row);
                last_bad = false;
            }
            Err(_) => {
                bad += 1;
                last_bad = true;
            }
        }
    }
    if last_bad {
        bad -= 1;
    }
    Ok((rows, bad))
}
