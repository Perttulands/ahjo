//! A seat that stops to ask its user something, with the real seat executor
//! and a real tmux session: it is reminded, asks again, and the step blocks
//! with its question in the reason the user and `run show` read (ahjo-qgx).
use ahjo_relay_engine::{Coordinator, LocalSeats, RunSettings, SeatExecutor, TranscriptRoots};
use ahjo_relay_model::RunStart;
use ahjo_testkit::{
    node::Node,
    tmux::{Server, stubbed_path, write_script},
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

const ASKED: &str = "I need about 6 GiB of host memory freed before the build can run. Should I stop the indexer, or will you free it?";
const ASKED_AGAIN: &str =
    "I am still waiting on the memory. Should I stop the indexer, or will you free it?";

/// A fake Claude that answers its brief with a question, and every reminder
/// with the question again, never with the done line.
fn fake_claude(transcripts: &Path) -> String {
    let file = transcripts.join("project/fake-session.jsonl");
    format!(
        r#"#!/bin/sh
printf '❯ '
IFS= read -r line
now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
mkdir -p "{dir}"
printf '{{"type":"user","origin":{{"kind":"human"}},"promptSource":"typed","timestamp":"%s","cwd":"%s","sessionId":"fake-conversation","message":{{"role":"user","content":"%s"}}}}\n' "$now" "$PWD" "$line" >> "{file}"
printf '{{"type":"assistant","timestamp":"%s","cwd":"%s","sessionId":"fake-conversation","message":{{"id":"msg_1","role":"assistant","model":"claude-fable-9","stop_reason":"end_turn","content":[{{"type":"text","text":"{asked}"}}]}}}}\n' "$now" "$PWD" >> "{file}"
printf '\n❯ '
while IFS= read -r line; do
  now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  printf '{{"type":"user","origin":{{"kind":"human"}},"promptSource":"typed","timestamp":"%s","cwd":"%s","sessionId":"fake-conversation","message":{{"role":"user","content":"reminded"}}}}\n' "$now" "$PWD" >> "{file}"
  printf '{{"type":"assistant","timestamp":"%s","cwd":"%s","sessionId":"fake-conversation","message":{{"id":"msg_2","role":"assistant","model":"claude-fable-9","stop_reason":"end_turn","content":[{{"type":"text","text":"{again}"}}]}}}}\n' "$now" "$PWD" >> "{file}"
  printf '\n❯ '
done
exec sleep 600
"#,
        dir = file.parent().unwrap().display(),
        file = file.display(),
        asked = ASKED,
        again = ASKED_AGAIN,
    )
}

const RELAY: &str = r#"schema = 7
id = "msn_build"
slug = "build"
title = "Build"
rev = 1

[[input_card]]
id = "inp_build"
title = "Build"
goal = "Build it"

[[step]]
id = "fmn_work"
formation = "solo"
title = "Work"
[step.brief]
goal = "Build it."
[[step.input]]
id = "port_in"
label = "Input"
[[step.output]]
id = "port_out"
label = "Result"
[[step.seat]]
id = "seat_work"
label = "Worker"
agent = "builder"
harness = "claude-code"
model = "default"
effort = "high"

[[end]]
id = "end_done"
title = "Done"
outcome = "done"

[[wire]]
id = "edge_start"
from = "inp_build:out"
to = "fmn_work:port_in"

[[wire]]
id = "edge_done"
from = "fmn_work:port_out"
to = "end_done:in"
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_seat_that_stops_to_ask_blocks_with_its_question() {
    let Some(server) = Server::start() else {
        return;
    };
    let fakes = server.dir().join("fakes");
    std::fs::create_dir(&fakes).unwrap();
    write_script(
        &fakes.join("claude"),
        fake_claude(&server.dir().join("claude-projects")),
    );
    // A session takes the PATH of the node that starts it, which is this
    // process: the fake must come first or the real harness would run.
    // SAFETY: this file's only test, before anything reads the environment.
    unsafe { std::env::set_var("PATH", stubbed_path(&fakes)) };

    let config = format!("[terminals]\nsocket = {:?}\n", server.socket_path());
    let node = Node::start(&[ahjo_terminals::LISTING], &config)
        .await
        .unwrap();
    let root = server.dir().join("relays-root");
    std::fs::create_dir_all(root.join("relays")).unwrap();
    std::fs::write(root.join("relays/build.relay.toml"), RELAY).unwrap();
    let workspace = server.dir().join("work");
    std::fs::create_dir(&workspace).unwrap();

    let seats = LocalSeats::new(
        node.sessions(),
        server.dir().join("seats"),
        "local".into(),
        TranscriptRoots {
            claude: server.dir().join("claude-projects"),
            ..TranscriptRoots::default()
        },
    )
    .with_reminder_grace(Duration::from_secs(1));
    let c = Coordinator::open(
        &root,
        RunSettings::default(),
        Box::new(SeatExecutor::new(
            Arc::new(seats),
            tokio::runtime::Handle::current(),
        )),
    )
    .unwrap();
    let id = c
        .start_relay(RunStart {
            relay: "build".into(),
            input_card_id: "inp_build".into(),
            expected_rev: 1,
            cwd: workspace.to_string_lossy().into(),
            inputs: BTreeMap::from([("brief".into(), "go".into())]),
            ..Default::default()
        })
        .unwrap();

    let deadline = Instant::now() + ahjo_testkit::timeout(Duration::from_secs(60));
    let run = loop {
        let run = c.run(&id).unwrap();
        if run.status == "blocked" || run.r#final {
            break run;
        }
        if Instant::now() > deadline {
            let screens: Vec<String> = server
                .run(&["list-sessions", "-F", "#{session_name}"])
                .lines()
                .map(|s| server.run(&["capture-pane", "-p", "-t", s]))
                .collect();
            panic!("the run did not block:\n{}", screens.join("\n"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(run.block_code, "seat_idle_without_sentinel", "{run:?}");
    let ledger =
        ahjo_relay_engine::Ledger::new(root.join("runs").join(format!("{id}.ndjson")), &id);
    let block = ledger
        .read()
        .unwrap()
        .into_iter()
        .rev()
        .find(|e| e.kind == "run_blocked")
        .unwrap();
    let reason = block.data["reason"].as_str().unwrap();
    assert!(
        reason.contains(&format!(" It last said: {ASKED_AGAIN}")),
        "{reason}"
    );
    let stopping = c.clone();
    tokio::task::spawn_blocking(move || {
        stopping
            .shutdown(Instant::now() + Duration::from_secs(10))
            .unwrap()
    })
    .await
    .unwrap();
}
