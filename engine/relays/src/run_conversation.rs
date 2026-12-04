//! What a seat's agent did in one attempt, read from its harness's own
//! conversation where the harness keeps it: the run's ledger names each
//! conversation file a seat's turn was found in (`seat_prompt_consumed`),
//! and the attempt's part of it runs from the seat's first dispatch in the
//! attempt to its first dispatch in a later one. Nothing is copied into
//! the run (ARCHITECTURE.md, Relays' conversations).

use crate::RunEvent;
use crate::conversation_story::{self, Story, Window};
use ahjo_relay_model::SeatConversation;
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::Path,
};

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
            files,
            ..SeatConversation::default()
        };
        if told.files.is_empty() {
            told.missing =
                "The agent never took its brief, so no conversation was found for it.".into();
            return Ok(told);
        }
        let read: fn(&[Value], Window, &mut Story) = match told.harness.as_str() {
            "claude-code" => conversation_story::claude,
            "openai-codex" => conversation_story::codex,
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
        for file in &told.files {
            match rows(Path::new(file)) {
                Ok(rows) => read(&rows, window, &mut story),
                Err(error) if error.kind() == io::ErrorKind::NotFound => gone.push(file.as_str()),
                Err(error) => {
                    return Err(crate::Error::new(
                        "io",
                        format!("reading the conversation {file}: {error}"),
                    ));
                }
            }
        }
        if gone.len() == told.files.len() {
            told.missing = format!(
                "The harness no longer keeps this conversation: {} is gone.",
                gone.join(", ")
            );
        }
        told.said = story.said;
        told.truncated = story.truncated;
        Ok(told)
    }
}

/// A conversation file's rows. A row the harness is still writing, or
/// cannot be read, is passed over.
fn rows(path: &Path) -> io::Result<Vec<Value>> {
    let mut input = BufReader::new(fs::File::open(path)?);
    let mut line = Vec::new();
    let mut rows = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if let Ok(row) = serde_json::from_slice(&line) {
            rows.push(row);
        }
    }
    Ok(rows)
}
