use super::super::adapter::{Pointer, Turn, TurnState};
use super::{changed, cwd_matches, matches_sentinel, pointer_matches, s};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Percent-encoding of a working directory, the way Grok names a session
/// group: unreserved ASCII stays, everything else is `%HH` in uppercase.
pub(super) fn encode_cwd(cwd: &str) -> String {
    let mut out = String::new();
    for byte in cwd.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `updates.jsonl` files for `cwd`: the encoded group, and any group whose
/// `.cwd` file records it because the encoded name was too long for a
/// directory.
pub(super) fn session_files(root: &Path, cwd: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let Some(cwd_text) = cwd.to_str() else {
        return Ok(out);
    };
    let encoded = encode_cwd(cwd_text);
    if encoded.len() <= 255 {
        push_group(&root.join(&encoded), &mut out)?;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || entry.file_name().to_str() == Some(encoded.as_str()) {
            continue;
        }
        let marker = entry.path().join(".cwd");
        let Ok(recorded) = fs::read_to_string(&marker) else {
            continue;
        };
        if cwd_matches(recorded.trim(), cwd) {
            push_group(&entry.path(), &mut out)?;
        }
    }
    Ok(out)
}

fn push_group(group: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(group) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let updates = entry.path().join("updates.jsonl");
        if updates.is_file() {
            out.push(updates);
        }
    }
    Ok(())
}

/// Reads one `updates.jsonl`. Completion waits for `turn_completed`: the
/// answer chunks can already hold the sentinel while the turn is still open.
pub(super) fn read_grok(
    path: &Path,
    rows: &[Value],
    pointer: &Pointer,
    sentinel: &str,
) -> io::Result<Turn> {
    let summary_path = path
        .parent()
        .map(|dir| dir.join("summary.json"))
        .unwrap_or_default();
    let Ok(bytes) = fs::read(&summary_path) else {
        return Ok(Turn::default());
    };
    let Ok(summary) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(Turn::default());
    };
    if !cwd_matches(s(&summary["info"], "cwd"), &pointer.cwd) {
        return Ok(Turn::default());
    }
    let sid = s(&summary["info"], "id");
    if sid.is_empty() {
        return Err(changed("Grok session has no native session identity"));
    }
    let effort = s(&summary, "reasoning_effort");
    let fallback_model = s(&summary, "current_model_id");
    let mut turn = Turn::default();
    let mut answer = String::new();
    for row in rows {
        let update = &row["params"]["update"];
        match s(update, "sessionUpdate") {
            "user_message_chunk" => {
                let said = s(&update["content"], "text");
                let next_model = model_id(update, fallback_model);
                if pointer_matches(said, &pointer.text) {
                    if turn.consumed && model_changed(&turn.model, next_model) {
                        return Err(changed("Grok model changed"));
                    }
                    answer.clear();
                    turn = Turn {
                        consumed: true,
                        session_id: sid.into(),
                        model: next_model.into(),
                        effort: effort.into(),
                        ..Turn::default()
                    };
                } else if turn.consumed {
                    if model_changed(&turn.model, next_model) {
                        return Err(changed("Grok model changed"));
                    }
                    turn.user_turns += 1;
                    answer.clear();
                    turn.state = TurnState::EndedWithoutSentinel;
                }
            }
            "agent_message_chunk" if turn.consumed => {
                answer.push_str(s(&update["content"], "text"));
                turn.state = TurnState::Pending;
            }
            "turn_completed" if turn.consumed => {
                let stop = s(update, "stop_reason");
                if stop == "cancelled" {
                    turn.user_turns += 1;
                    answer.clear();
                    turn.state = TurnState::EndedWithoutSentinel;
                    continue;
                }
                if matches!(stop, "end_turn" | "") && matches_sentinel(&answer, sentinel) {
                    turn.state = TurnState::Completed {
                        text: answer.clone(),
                    };
                    return Ok(turn);
                }
                if !answer.is_empty() {
                    turn.last_reply.clone_from(&answer);
                }
                turn.state = TurnState::EndedWithoutSentinel;
            }
            _ => {}
        }
    }
    Ok(turn)
}

fn model_id<'a>(update: &'a Value, fallback: &'a str) -> &'a str {
    let id = s(&update["_meta"], "modelId");
    if id.is_empty() { fallback } else { id }
}

fn model_changed(seen: &str, next: &str) -> bool {
    !seen.is_empty() && !next.is_empty() && seen != next
}
