//! Freehand keeps each session in a folder of its own under
//! `$FREEHAND_HOME/sessions/<id>/`: `session.json` names the folder it runs
//! in, `config.json` its model and effort (which `/model` and `/effort`
//! rewrite), `.state/meta.json` whether a turn runs, and
//! `log/journal.jsonl` an append-only row for each user message
//! (`user`), model response (`model_call`, with its tokens), reply
//! (`assistant`) and command (`tool_call`, `tool_result`). The journal is
//! read here, never `transcript.json`: the model may rewrite that.
//!
//! A turn ends when the model replies without calling a tool, and the
//! journal writes no row for that; `meta.json`, written after the reply,
//! then no longer says the session is running.
use super::super::adapter::{Pointer, Turn, TurnState};
use super::{changed, cwd_matches, matches_sentinel, pointer_matches, s};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The journals of the sessions Freehand started in `cwd`.
pub(super) fn session_files(root: &Path, cwd: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let journal = entry.path().join("log/journal.jsonl");
        if journal.is_file()
            && read_json(&entry.path().join("session.json"))
                .is_some_and(|info| cwd_matches(s(&info, "cwd"), cwd))
        {
            out.push(journal);
        }
    }
    Ok(out)
}

fn read_json(path: &Path) -> Option<Value> {
    // Freehand writes these whole, through a rename.
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// The session folder a journal belongs to.
fn session_dir(journal: &Path) -> Option<&Path> {
    journal.parent()?.parent()
}

/// What the user wrote: Freehand puts its context (environment,
/// instructions, skills) before the first message of a session.
pub(crate) fn said(text: &str) -> &str {
    let text = match text.strip_prefix("<context>") {
        Some(rest) => rest.split_once("</context>").map_or("", |(_, said)| said),
        None => text,
    };
    text.trim()
}

/// Whether a user row holds the dispatched pointer.
pub(crate) fn is_pointer(row: &Value, pointer: &str) -> bool {
    s(row, "kind") == "user" && {
        let said = said(s(row, "text"));
        pointer_matches(said, pointer) || said == pointer.trim()
    }
}

/// Whether the session has stopped running a turn since `since`, as its
/// `meta.json` says. A `meta.json` older than that is from an earlier turn.
fn stopped_since(dir: &Path, since: f64) -> bool {
    let path = dir.join(".state/meta.json");
    let written = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0.0, |at: Duration| at.as_secs_f64());
    written >= since && read_json(&path).is_some_and(|meta| s(&meta, "status") != "running")
}

/// Reads one session's journal.
pub(super) fn read_freehand(
    path: &Path,
    rows: &[Value],
    pointer: &Pointer,
    sentinel: &str,
) -> io::Result<Turn> {
    let Some(dir) = session_dir(path) else {
        return Ok(Turn::default());
    };
    let Some(info) = read_json(&dir.join("session.json")) else {
        return Ok(Turn::default());
    };
    if !cwd_matches(s(&info, "cwd"), &pointer.cwd) {
        return Ok(Turn::default());
    }
    let id = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
    if id.is_empty() {
        return Err(changed("Freehand session has no native session identity"));
    }
    let config = read_json(&dir.join("config.json")).unwrap_or_default();
    let mut turn = Turn::default();
    // The last reply, and when it was written, while no command followed it.
    let mut reply: Option<(String, f64)> = None;
    for row in rows {
        match s(row, "kind") {
            "user" if is_pointer(row, &pointer.text) => {
                turn = Turn {
                    consumed: true,
                    session_id: id.into(),
                    model: s(&config, "model").into(),
                    effort: s(&config, "reasoning_effort").into(),
                    ..Turn::default()
                };
                reply = None;
            }
            // A message queued during the turn joins it; one sent after
            // it starts another.
            "user" if turn.consumed => {
                turn.user_turns += 1;
                if !row["queued"].as_bool().unwrap_or(false)
                    && !row["context_only"].as_bool().unwrap_or(false)
                {
                    turn.state = TurnState::EndedWithoutSentinel;
                }
                reply = None;
            }
            "model_call" if turn.consumed => {
                let model = match s(row, "request_model") {
                    "" => s(row, "model"),
                    model => model,
                };
                if !model.is_empty() {
                    if turn.state == TurnState::Pending
                        && !turn.model.is_empty()
                        && !turn.model.eq_ignore_ascii_case(model)
                    {
                        return Err(changed("Freehand model changed"));
                    }
                    turn.model = model.into();
                }
            }
            "assistant" if turn.consumed => {
                let text = s(row, "text");
                text.clone_into(&mut turn.last_reply);
                reply = Some((text.into(), row["ts"].as_f64().unwrap_or(0.0)));
                if turn.state != TurnState::EndedWithoutSentinel {
                    turn.state = TurnState::Pending;
                }
            }
            "tool_call" if turn.consumed => {
                reply = None;
                turn.state = TurnState::Pending;
            }
            // An error, or the user pressing Esc, ends the turn without a reply.
            "turn_end" | "interrupt" if turn.consumed => {
                reply = None;
                turn.state = TurnState::EndedWithoutSentinel;
            }
            _ => {}
        }
    }
    if turn.consumed
        && turn.state == TurnState::Pending
        && let Some((text, at)) = reply
        && stopped_since(dir, at)
    {
        // The effort the session ran with, as it stands now: `/effort` during
        // the turn shows as a change.
        turn.effort = s(&config, "reasoning_effort").into();
        if matches_sentinel(&text, sentinel) {
            turn.state = TurnState::Completed { text };
        } else {
            turn.state = TurnState::EndedWithoutSentinel;
        }
    }
    Ok(turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_wrote_is_after_the_context() {
        assert_eq!(
            said(
                "<context>\n<environment>\ncwd: /w\n</environment>\n</context>\n\nRead the brief."
            ),
            "Read the brief."
        );
        assert_eq!(said("plain\n"), "plain");
        assert_eq!(said("<context>never closed"), "");
    }
}
