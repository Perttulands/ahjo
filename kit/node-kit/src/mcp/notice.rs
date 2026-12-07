//! What the connectors' door (`[node] connectors`) keeps and tells the
//! user. Every call through it that changes something is recorded, one JSON
//! line in `connector-writes.jsonl` in the node's dir, where the user looks
//! when they want to; a write the user asks for in a chat is routine and is
//! not mailed (Perttu, 2026-12-06: "Only mail me if I need to do something
//! or really know something"). The configured command is run, with `{kind:
//! "connector_write", subject, body}` on stdin as `[relays] notify_command`
//! is, only for:
//!
//! - a tool the set names in [`super::sets::ToolSet::alerts`], such as
//!   launching or steering an agent;
//! - a client never seen through the door before (its set, the product its
//!   User-Agent names, and the Cloudflare Access user when the tunnel says
//!   it), on its first message of any kind: a stolen
//!   connector credential used from another client is told at once, even if
//!   it only reads; the clients seen are kept in `connector-clients`;
//! - a write that could not be recorded.
//!
//! A notice runs beside the call and never holds it up; one that fails is
//! said in the node's log.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use axum::http::HeaderMap;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::rpc::Caller;

/// The longest text of one argument a record shows.
const ARGUMENT: usize = 300;
/// The longest the arguments are shown in all.
const ARGUMENTS: usize = 2000;

/// The record of writes, in the node's dir.
pub(crate) const WRITES: &str = "connector-writes.jsonl";
/// The clients seen through the door, one per line, in the node's dir.
pub(crate) const CLIENTS: &str = "connector-clients";

/// What the door keeps and whom it tells.
pub(crate) struct Door {
    notify: Option<PathBuf>,
    writes: PathBuf,
    clients: PathBuf,
    seen: Mutex<HashSet<String>>,
}

impl Door {
    /// The door of the node whose dir is `dir`, with the clients it has
    /// seen before.
    pub(crate) fn open(dir: &Path, notify: Option<PathBuf>) -> std::io::Result<Door> {
        let clients = dir.join(CLIENTS);
        let seen = match std::fs::read_to_string(&clients) {
            Ok(text) => text.lines().map(str::to_owned).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashSet::new(),
            Err(error) => return Err(error),
        };
        Ok(Door {
            notify,
            writes: dir.join(WRITES),
            clients,
            seen: Mutex::new(seen),
        })
    }

    /// A message came through the door to `set` with `headers`: tells the
    /// user if its client is one never seen before.
    pub(super) fn arrived(&self, set: &str, who: &str, headers: &HeaderMap) {
        let client = client(set, headers);
        {
            let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            if !seen.insert(client.clone()) {
                return;
            }
        }
        let kept = append(&self.clients, &format!("{client}\n"));
        if let Err(why) = &kept {
            eprintln!(
                "ahjo: keeping the connector client in {} failed: {why}",
                self.clients.display()
            );
        }
        eprintln!("ahjo: a new connector client: {client}");
        self.tell(
            format!("Ahjo: a new client is using the {set} connector"),
            format!(
                "A client the node has not seen before sent its first message to the {set} \
                 connector: {client}, from {who}.\n\n\
                 If you just connected a chat app or it updated, this is it and nothing \
                 needs doing. If not, someone may be using a stolen connector credential: \
                 turn the connector off (Cloudflare Access or the tunnel) and look at {}.",
                self.writes.display()
            ),
        );
    }

    /// `caller` ran `tool`, which changes something, with the arguments
    /// `args` ([`shown`]): records it, and tells the user if `alert`.
    pub(super) fn wrote(&self, caller: &Caller, tool: &str, args: &str, ok: bool, alert: bool) {
        let set = caller.set.unwrap_or("?");
        let outcome = if ok { "done" } else { "failed" };
        let line = json!({
            "at": jiff::Timestamp::now().to_string(),
            "set": set,
            "tool": tool,
            "outcome": outcome,
            "who": caller.who,
            "arguments": args,
        });
        let recorded = append(&self.writes, &format!("{line}\n"));
        if let Err(why) = &recorded {
            eprintln!(
                "ahjo: recording a connector write in {} failed: {why}",
                self.writes.display()
            );
        }
        if !alert && recorded.is_ok() {
            return;
        }
        let unrecorded = match recorded {
            Ok(()) => String::new(),
            Err(why) => format!(
                "\n\nIt could not be recorded in {} ({why}), so it is mailed instead.",
                self.writes.display()
            ),
        };
        self.tell(
            format!("Ahjo: the {set} connector ran {tool}"),
            format!(
                "The {set} connector ran {tool} on the node ({outcome}), from {}.\n\n\
                 Arguments:\n{args}\n\n\
                 If you did not ask for this in a chat, stop what it started and look at the \
                 conversation it came from.{unrecorded}",
                caller.who,
            ),
        );
    }

    fn tell(&self, subject: String, body: String) {
        let Some(command) = self.notify.clone() else {
            return;
        };
        let notice = json!({ "kind": "connector_write", "subject": subject, "body": body });
        tokio::spawn(async move {
            if let Err(why) = run(&command, &notice).await {
                eprintln!("ahjo: notice {} failed: {why}", command.display());
            }
        });
    }
}

/// A client as the door tells clients apart: the set, the product its
/// User-Agent names without its version (an app's update is no new
/// client), and the Cloudflare Access user when the tunnel says it. Not
/// the country: ChatGPT calls from servers in many (2026-12-07: BE, NZ,
/// PL in a day), and each would be told as new.
fn client(set: &str, headers: &HeaderMap) -> String {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("-")
            .to_owned()
    };
    let agent = header("user-agent");
    let product = agent
        .split(['/', ' '])
        .next()
        .filter(|p| !p.is_empty())
        .unwrap_or("-");
    format!(
        "set={set} agent={product} user={}",
        header("cf-access-authenticated-user-email"),
    )
}

fn append(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

async fn run(command: &Path, notice: &Value) -> std::io::Result<()> {
    let mut child = tokio::process::Command::new(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(false)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(notice.to_string().as_bytes()).await?;
    }
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("it ended with {status}")))
    }
}

/// The arguments as a notice shows them: each long text cut, the whole cut.
pub(super) fn shown(args: &Value) -> String {
    let mut args = args.clone();
    cut(&mut args);
    let text = serde_json::to_string_pretty(&args).unwrap_or_default();
    match text.char_indices().nth(ARGUMENTS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

fn cut(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some((at, _)) = text.char_indices().nth(ARGUMENT) {
                let more = text.chars().count() - ARGUMENT;
                *text = format!("{}… ({more} more characters)", &text[..at]);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(cut),
        Value::Object(fields) => fields.values_mut().for_each(cut),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_arguments_are_cut() {
        let long = "x".repeat(ARGUMENT + 5);
        let text = shown(&json!({"path": "/srv/a.md", "content": long}));
        assert!(text.contains("/srv/a.md"), "{text}");
        assert!(text.contains("… (5 more characters)"), "{text}");
        let many: Vec<String> = (0..100).map(|i| format!("{i:0>40}")).collect();
        assert!(shown(&json!(many)).chars().count() <= ARGUMENTS + 1);
    }
}
