//! A saved agent's track record through the command line: `agent record` adds
//! one entry and keeps the rest; `agent edit --track-record` replaces them all.
use ahjo_testkit::{fresh_dir, node::Node, sessions};
use serde_json::Value;

async fn ahjo(node: &Node, args: &[&str]) -> Value {
    let out = tokio::process::Command::new(env!("CARGO_BIN_EXE_ahjo"))
        .args(args)
        .args(["--json", "--node", &node.url()])
        .env("XDG_CONFIG_HOME", fresh_dir("ahjo-saved-agents-xdg"))
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "ahjo {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn texts(answer: &Value) -> Vec<&str> {
    answer["agent"]["track_record"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["text"].as_str().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn record_adds_one_entry_and_edit_replaces_the_track_record() {
    let home = fresh_dir("ahjo-saved-agents-home");
    let config = format!("[harness]\nhome = {home:?}\npath = []\n");
    let node = Node::start(&[sessions::LISTING, ahjo_harness::LISTING], &config)
        .await
        .unwrap();

    let first = ahjo(
        &node,
        &[
            "agent",
            "record",
            "scout",
            "Mapped the engine",
            "--by",
            "claude-7",
        ],
    )
    .await;
    let entry = &first["agent"]["track_record"][0];
    assert_eq!(entry["by"], "agent:claude-7");
    assert!(entry["at"].as_str().unwrap().starts_with("20"), "{entry}");
    let second = ahjo(&node, &["agent", "record", "scout", "Missed a caller"]).await;
    assert_eq!(texts(&second), ["Mapped the engine", "Missed a caller"]);
    assert_eq!(second["agent"]["track_record"][1]["by"], "agent:ahjo");

    let replaced = ahjo(
        &node,
        &[
            "agent",
            "edit",
            "scout",
            "--track-record",
            r#"{"at":"2026-12-01T09:00:00Z","by":"human:ui","text":"Only this"}"#,
        ],
    )
    .await;
    assert_eq!(texts(&replaced), ["Only this"]);
    let shown = ahjo(&node, &["agent", "show", "scout"]).await;
    assert_eq!(texts(&shown), ["Only this"]);
    assert_eq!(
        shown["agent"]["instructions"],
        replaced["agent"]["instructions"]
    );
}
