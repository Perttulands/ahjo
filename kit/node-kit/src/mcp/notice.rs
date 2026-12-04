//! A notice to the user for every call through the connectors' door
//! (`[node] connectors`) that changes something: the configured command
//! gets `{kind: "connector_write", subject, body}` on stdin, as `[relays]
//! notify_command` does. It runs beside the call and never holds it up; a
//! notice that fails is said in the node's log.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::rpc::Caller;

/// The longest text of one argument a notice shows.
const ARGUMENT: usize = 300;
/// The longest the arguments are shown in all.
const ARGUMENTS: usize = 2000;

pub(super) fn send(command: Option<&Path>, caller: &Caller, tool: &str, args: &str, ok: bool) {
    let Some(command) = command else { return };
    let set = caller.set.unwrap_or("?");
    let notice = json!({
        "kind": "connector_write",
        "subject": format!("Ahjo: the {set} connector ran {tool}"),
        "body": format!(
            "The {set} connector ran {tool} on the node ({}), from {}.\n\n\
             Arguments:\n{args}\n\n\
             If you did not ask for this in a chat, stop what it started and look at the \
             conversation it came from.",
            if ok { "done" } else { "it failed" },
            caller.who,
        ),
    });
    let command: PathBuf = command.to_owned();
    tokio::spawn(async move {
        if let Err(why) = run(&command, &notice).await {
            eprintln!("ahjo: notice {} failed: {why}", command.display());
        }
    });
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
