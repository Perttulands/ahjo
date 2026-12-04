//! A harness's conversation told as a story: what the agent said, and under
//! each thing it said, the actions it took before it said more, each summed
//! up as a tool and what it acted on. Claude Code's and Codex's own files
//! are read; the harness's own reasoning, and what a tool answered, are
//! left in the raw files.

use ahjo_relay_model::{Action, Said};
use serde_json::Value;
use std::collections::HashMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// The longest one thing said carries; the rest is in the raw files.
const TEXT_MAX: usize = 16 << 10;
/// The longest target an action carries.
const TARGET_MAX: usize = 240;
/// The most one story carries, in bytes of text, before it is cut.
const STORY_MAX: usize = 1 << 20;

/// When the story starts and ends: only rows at or after `from` and before
/// `until` count.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Window {
    pub from: Option<OffsetDateTime>,
    pub until: Option<OffsetDateTime>,
}

impl Window {
    fn holds(&self, at: &str) -> bool {
        let Some(at) = parse(at) else {
            // A row without a time belongs to the one before it.
            return true;
        };
        self.from.is_none_or(|from| at >= from) && self.until.is_none_or(|until| at < until)
    }
}

pub(crate) fn parse(at: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339).ok()
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// The story so far.
#[derive(Default)]
pub(crate) struct Story {
    pub said: Vec<Said>,
    pub truncated: bool,
    bytes: usize,
    /// The folder paths are told from, when one is under it.
    cwd: String,
    /// The node's home folder, told as `~`.
    home: Option<String>,
    /// Open actions by their call id: where they are and when they began.
    open: HashMap<String, (usize, usize, Option<OffsetDateTime>)>,
}

impl Story {
    /// A story that tells paths under `home` from `~`.
    pub(crate) fn told_from(home: Option<String>) -> Self {
        Story {
            home,
            ..Story::default()
        }
    }

    fn full(&mut self, more: usize) -> bool {
        if self.bytes + more > STORY_MAX {
            self.truncated = true;
            return true;
        }
        self.bytes += more;
        false
    }

    fn say(&mut self, at: &str, by: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() || self.full(text.len()) {
            return;
        }
        let text = cap(text, TEXT_MAX);
        // The agent's words in a row, with nothing done between, are one.
        if let Some(last) = self.said.last_mut()
            && last.by == by
            && last.actions.is_empty()
            && !last.text.is_empty()
        {
            last.text.push_str("\n\n");
            last.text.push_str(&text);
            return;
        }
        self.said.push(Said {
            at: at.to_owned(),
            by: by.to_owned(),
            text,
            actions: vec![],
        });
    }

    /// The agent took an action; `call` names it for its result.
    fn act(&mut self, at: &str, call: &str, tool: &str, target: &str) {
        let target = self.told(target);
        if self.full(tool.len() + target.len()) {
            return;
        }
        if self.said.last().is_none_or(|last| last.by != "agent") {
            self.said.push(Said {
                at: at.to_owned(),
                by: "agent".into(),
                text: String::new(),
                actions: vec![],
            });
        }
        let i = self.said.len() - 1;
        let actions = &mut self.said[i].actions;
        // The same action again, straight after: counted, not repeated.
        let j = match actions.last_mut() {
            Some(last) if last.tool == tool && last.target == target => {
                last.times += 1;
                actions.len() - 1
            }
            _ => {
                actions.push(Action {
                    at: at.to_owned(),
                    tool: tool.to_owned(),
                    target,
                    took_ms: 0,
                    failed: false,
                    times: 1,
                });
                actions.len() - 1
            }
        };
        if !call.is_empty() {
            self.open.insert(call.to_owned(), (i, j, parse(at)));
        }
    }

    /// An action's result came: how long it took and whether it failed.
    fn ended(&mut self, call: &str, at: &str, failed: bool) {
        let Some((i, j, began)) = self.open.remove(call) else {
            return;
        };
        let took = began
            .zip(parse(at))
            .map(|(from, to)| (to - from).whole_milliseconds().max(0) as u64)
            .unwrap_or(0);
        self.finish(i, j, took, failed);
    }

    fn finish(&mut self, i: usize, j: usize, took_ms: u64, failed: bool) {
        if let Some(action) = self.said.get_mut(i).and_then(|s| s.actions.get_mut(j)) {
            action.took_ms += took_ms;
            action.failed |= failed;
        }
    }

    /// A path as the user reads it: inside the conversation's folder, from
    /// there; one line; not too long.
    fn told(&self, target: &str) -> String {
        let target = target.strip_prefix("file://").unwrap_or(target);
        let target = if self.cwd.is_empty() {
            target
        } else {
            target
                .strip_prefix(self.cwd.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
                .filter(|rest| !rest.is_empty())
                .unwrap_or(target)
        };
        let line = target.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        // The home folder, as a shell writes it.
        let line = match &self.home {
            Some(home) if home.len() > 1 => line.replace(home.as_str(), "~"),
            _ => line.to_owned(),
        };
        let mut told = cap(line.trim(), TARGET_MAX);
        if target.trim().lines().count() > 1 && !told.ends_with('…') {
            told.push_str(" …");
        }
        told
    }
}

/// Cuts at a character boundary, marking the cut.
fn cap(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(max);
    format!("{}…", &text[..end])
}

/// Text blocks of a message's content, or the content itself.
fn words(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| matches!(s(b, "type"), "text" | "Text" | "input_text" | "output_text"))
                .map(|b| s(b, "text"))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

/// What a harness puts in the user's place that the user did not type: its
/// own notices and commands, in tags.
fn typed(text: &str) -> bool {
    let text = text.trim_start();
    !text.is_empty() && !text.starts_with('<') && !text.starts_with("# AGENTS.md instructions")
}

/// Claude Code's conversation: rows of `user` and `assistant` messages,
/// a tool's use in the assistant's content and its result in the user's.
/// A helper agent's rows (`isSidechain`) are its own story.
pub(crate) fn claude(rows: &[Value], window: Window, story: &mut Story) {
    for r in rows {
        let at = s(r, "timestamp");
        if r["isSidechain"] == true || !window.holds(at) {
            continue;
        }
        if story.cwd.is_empty() {
            story.cwd = s(r, "cwd").to_owned();
        }
        let content = &r["message"]["content"];
        match s(r, "type") {
            "assistant" => {
                for block in content.as_array().into_iter().flatten() {
                    match s(block, "type") {
                        "text" => story.say(at, "agent", s(block, "text")),
                        "tool_use" => {
                            let tool = s(block, "name");
                            let target = claude_target(tool, &block["input"], story);
                            story.act(at, s(block, "id"), tool, &target)
                        }
                        _ => {}
                    }
                }
            }
            // Rows the harness wrote itself (`isMeta`), and the summary it
            // writes when it compacts the conversation, nobody sent.
            "user" if r["isMeta"] != true && r["isCompactSummary"] != true => {
                if let Some(text) = content.as_str() {
                    if typed(text) {
                        story.say(at, "user", text);
                    }
                    continue;
                }
                for block in content.as_array().into_iter().flatten() {
                    match s(block, "type") {
                        "tool_result" => {
                            story.ended(s(block, "tool_use_id"), at, block["is_error"] == true)
                        }
                        "text" if typed(s(block, "text")) => {
                            story.say(at, "user", s(block, "text"))
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// What a Claude Code tool acted on, from its input.
fn claude_target(tool: &str, input: &Value, story: &Story) -> String {
    let first = |keys: &[&str]| {
        keys.iter()
            .map(|k| s(input, k))
            .find(|v| !v.is_empty())
            .unwrap_or("")
            .to_owned()
    };
    match tool {
        "Grep" => {
            let path = s(input, "path");
            if path.is_empty() {
                s(input, "pattern").to_owned()
            } else {
                format!("{} in {}", s(input, "pattern"), story.told(path))
            }
        }
        "Agent" | "Task" => first(&["description", "subagent_type", "prompt"]),
        "TodoWrite" => String::new(),
        _ => first(&[
            "file_path",
            "notebook_path",
            "path",
            "command",
            "pattern",
            "url",
            "query",
            "skill",
            "description",
            "prompt",
        ]),
    }
}

/// Codex's conversation. Codex records each item it finished
/// (`item_completed`): the agent's messages, the commands it ran with how
/// long each took and its exit code, the files it changed, the pictures it
/// looked at. An older Codex wrote only the model's own items
/// (`response_item`), which are read when there are no finished items.
pub(crate) fn codex(rows: &[Value], window: Window, story: &mut Story) {
    if story.cwd.is_empty() {
        story.cwd = rows
            .iter()
            .find(|r| s(r, "type") == "session_meta")
            .map(|r| s(&r["payload"], "cwd").to_owned())
            .unwrap_or_default();
    }
    let items = rows
        .iter()
        .any(|r| s(r, "type") == "event_msg" && s(&r["payload"], "type") == "item_completed");
    for r in rows {
        let at = s(r, "timestamp");
        if !window.holds(at) {
            continue;
        }
        let p = &r["payload"];
        if items {
            if s(r, "type") == "event_msg" && s(p, "type") == "item_completed" {
                codex_item(at, &p["item"], story);
            }
        } else if s(r, "type") == "response_item" {
            codex_response(at, p, story);
        }
    }
}

fn codex_item(at: &str, item: &Value, story: &mut Story) {
    match s(item, "type") {
        "AgentMessage" => story.say(at, "agent", &words(&item["content"])),
        "UserMessage" => {
            let text = words(&item["content"]);
            if typed(&text) {
                story.say(at, "user", &text);
            }
        }
        "CommandExecution" => {
            let took = item["duration"]["secs"].as_u64().unwrap_or(0) * 1000
                + item["duration"]["nanos"].as_u64().unwrap_or(0) / 1_000_000;
            // The row is written when the command ended.
            let began = parse(at)
                .and_then(|end| end.checked_sub(time::Duration::milliseconds(took as i64)))
                .and_then(|t| t.format(&Rfc3339).ok())
                .unwrap_or_else(|| at.to_owned());
            let (tool, target) = codex_command(item);
            story.act(&began, "", &tool, &target);
            let failed = item["exit_code"].as_i64().is_some_and(|code| code != 0)
                || s(item, "status") == "failed";
            if let Some(last) = story.said.last() {
                let i = story.said.len() - 1;
                let j = last.actions.len().saturating_sub(1);
                story.finish(i, j, took, failed);
            }
        }
        "FileChange" => {
            let paths: Vec<&str> = item["changes"]
                .as_object()
                .map(|c| c.keys().map(String::as_str).collect())
                .unwrap_or_default();
            for path in paths {
                story.act(at, "", "Edit", path);
            }
        }
        "ImageView" => story.act(at, "", "View", s(item, "path")),
        "Extension" => {
            let kind = s(item, "kind");
            let target = match kind {
                "clock.sleep" => format!("{} s", item["durationMs"].as_u64().unwrap_or(0) / 1000),
                _ => s(item, "query").to_owned(),
            };
            let tool = match kind {
                "web.search" => "Web",
                "clock.sleep" => "Sleep",
                other => other,
            };
            story.act(at, "", tool, &target);
        }
        "SubAgentActivity" if s(item, "kind") == "started" => {
            story.act(at, "", "Agent", s(item, "agent_path"))
        }
        _ => {}
    }
}

/// A command Codex ran, as the tool it amounts to: reading, searching or
/// listing files when Codex read it so, else the command line itself.
fn codex_command(item: &Value) -> (String, String) {
    let parsed: Vec<&Value> = item["parsed_cmd"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let all = |kind: &str| !parsed.is_empty() && parsed.iter().all(|p| s(p, "type") == kind);
    let joined = |key: &str| {
        parsed
            .iter()
            .map(|p| s(p, key))
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if all("read") {
        return ("Read".into(), joined("path"));
    }
    if all("search") {
        return ("Search".into(), joined("query"));
    }
    if all("list_files") {
        return ("List".into(), joined("path"));
    }
    let command = item["command"].as_array();
    let line = match command.map(Vec::as_slice) {
        // `bash -lc <line>`: the line is what was run.
        Some([_, flag, line]) if flag.as_str().is_some_and(|f| f.starts_with('-')) => {
            line.as_str().unwrap_or("").to_owned()
        }
        Some(parts) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        None => s(item, "command").to_owned(),
    };
    ("Bash".into(), line)
}

fn codex_response(at: &str, p: &Value, story: &mut Story) {
    match s(p, "type") {
        "message" if s(p, "role") == "assistant" => story.say(at, "agent", &words(&p["content"])),
        "message" if s(p, "role") == "user" => {
            let text = words(&p["content"]);
            if typed(&text) {
                story.say(at, "user", &text);
            }
        }
        "function_call" => {
            let args: Value = serde_json::from_str(s(p, "arguments")).unwrap_or(Value::Null);
            let target = match &args["command"] {
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                Value::String(line) => line.clone(),
                _ => ["cmd", "path", "query"]
                    .iter()
                    .map(|k| s(&args, k))
                    .find(|v| !v.is_empty())
                    .unwrap_or("")
                    .to_owned(),
            };
            story.act(at, s(p, "call_id"), s(p, "name"), &target);
        }
        "custom_tool_call" => story.act(at, s(p, "call_id"), s(p, "name"), s(p, "input")),
        "function_call_output" | "custom_tool_call_output" => {
            story.ended(s(p, "call_id"), at, false)
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Value> {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
    fn lines(story: &Story) -> Vec<String> {
        let mut out = vec![];
        for said in &story.said {
            out.push(format!("{} {}: {}", &said.at[11..19], said.by, said.text));
            for a in &said.actions {
                let mut line = format!("  {} {} {}", &a.at[11..19], a.tool, a.target);
                if a.times > 1 {
                    line += &format!(" ×{}", a.times);
                }
                if a.took_ms > 0 {
                    line += &format!(" {}ms", a.took_ms);
                }
                if a.failed {
                    line += " failed";
                }
                out.push(line);
            }
        }
        out
    }

    #[test]
    fn claude_tells_its_words_with_its_actions_under_them() {
        let mut story = Story::default();
        claude(
            &rows(include_str!("../tests/fixtures/conversations/claude.jsonl")),
            Window::default(),
            &mut story,
        );
        assert_eq!(
            lines(&story),
            [
                "10:00:00 user: Read the file /w/brief.md and execute it exactly; it is your whole brief.",
                "10:00:02 agent: I'll read the brief first.",
                "  10:00:02 Read brief.md 1000ms",
                "  10:00:04 Bash cargo test -p x …",
                "10:00:10 agent: The test fails; I'll fix the loop.",
                "  10:00:10 Edit src/x.rs",
                "  10:00:11 Bash cargo test -p x ×2 4000ms failed",
                "  10:00:20 Grep fn main in src",
                "10:00:30 agent: Done. The test passes.",
            ]
        );
        assert!(!story.truncated);
    }

    #[test]
    fn codex_tells_its_finished_items() {
        let mut story = Story::default();
        codex(
            &rows(include_str!("../tests/fixtures/conversations/codex.jsonl")),
            Window::default(),
            &mut story,
        );
        assert_eq!(
            lines(&story),
            [
                "08:00:01 user: Read the file /w/brief.md and execute it exactly; it is your whole brief.",
                "08:00:03 agent: I’ll read the brief.",
                "  08:00:04 Read brief.md",
                "  08:00:05 Search TODO",
                "  08:00:06 Bash cargo build 14000ms",
                "08:00:30 agent: The build passes. Changing the file next.",
                "  08:00:31 Edit src/lib.rs",
                "  08:00:32 Bash false failed",
                "  08:00:33 View shot.png",
                "08:00:40 agent: Done.",
            ]
        );
    }

    #[test]
    fn the_home_folder_is_told_as_a_tilde() {
        let mut story = Story::told_from(Some("/home/u".into()));
        story.act(
            "2026-12-01T10:00:00Z",
            "",
            "Bash",
            "cat /home/u/a /home/u/b",
        );
        assert_eq!(story.said[0].actions[0].target, "cat ~/a ~/b");
    }

    #[test]
    fn a_window_keeps_one_attempts_part() {
        let mut story = Story::default();
        claude(
            &rows(include_str!("../tests/fixtures/conversations/claude.jsonl")),
            Window {
                from: parse("2026-12-01T10:00:09Z"),
                until: parse("2026-12-01T10:00:25Z"),
            },
            &mut story,
        );
        let said: Vec<&str> = story.said.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(said, ["The test fails; I'll fix the loop."]);
    }

    #[test]
    fn an_older_codex_is_read_from_its_model_items() {
        let mut story = Story::default();
        codex(
            &rows(
                r#"{"timestamp":"2026-12-01T08:00:00Z","type":"session_meta","payload":{"cwd":"/w"}}
{"timestamp":"2026-12-01T08:00:01Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Looking."}]}}
{"timestamp":"2026-12-01T08:00:02Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"ls\"]}","call_id":"c1"}}
{"timestamp":"2026-12-01T08:00:05Z","type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"x"}}"#,
            ),
            Window::default(),
            &mut story,
        );
        assert_eq!(
            lines(&story),
            [
                "08:00:01 agent: Looking.",
                "  08:00:02 shell bash -lc ls 3000ms"
            ]
        );
    }
}
