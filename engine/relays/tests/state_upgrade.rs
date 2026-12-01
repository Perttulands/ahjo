//! A node folder from the time relays were called missions is moved into
//! place once, and what it held reads as before.
use ahjo_relay_engine::{Coordinator, LabExecutor, RunSettings, Store};
use ahjo_relay_model::{GateKind, RunStart};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

const OLD_RELAY: &str = r#"schema = 6
id = "msn_old"
slug = "old"
title = "Old"
rev = 2

[[input_card]]
id = "inp_start"
title = "Start"

[[step]]
id = "fmn_work"
title = "Work"
formation = "orchestrated"
environment = "builder/linux" # where it ran

[[step.seat]]
id = "seat_lead"
label = "Lead"
controller = true

[[step.seat]]
id = "seat_helper"
label = "Helper"
controller = false

[[gate]]
id = "gate_review"
title = "Review"
kinds = ["human", "step"]

[[end]]
id = "end_done"
title = "Done"
outcome = "done"

[[limit]]
id = "lim_work"
title = "Limit"
scope = "fmn_work"
rounds = 2

[[connection]]
id = "wire_first"
from = "inp_start:out"
to = "fmn_work:in"
"#;

const OLD_LAYOUT: &str = r#"schema = 3
mission_id = "msn_old"
mission_rev = 2

[[card]]
id = "fmn_work"
x = 40
y = 20
"#;

const OLD_NOTES: &str = r#"schema = 3
mission_id = "msn_old"
rev = 1
updated_at = "2026-01-01T00:00:00Z"

[[entry]]
id = "nte_own"
target = "mission"
author = "human:ui"
created_at = "2026-01-01T00:00:00Z"
text = "The mission's own note stays as written."
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Every file under `dir` that is text.
fn texts(dir: &Path) -> Vec<(std::path::PathBuf, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(texts(&path));
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            found.push((path, text));
        }
    }
    found
}

/// Runs a relay in a node of today, then puts its folder back the way an
/// Ahjo of the mission days kept it.
fn old_node(node: &Path) -> (String, serde_json::Value) {
    let root = Store::root_in(node);
    write(
        &root.join("relays/hello.relay.toml"),
        include_str!("parity/runs/relays/solo-lab.relay.toml"),
    );
    let c = Coordinator::open(&root, RunSettings::default(), Box::new(LabExecutor)).unwrap();
    let id = c
        .start_relay(RunStart {
            relay: "hello".into(),
            input_card_id: "inp_hello".into(),
            expected_rev: 1,
            inputs: BTreeMap::from([("brief".into(), "hello".into())]),
            ..Default::default()
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !c.run(&id).unwrap().r#final {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    c.shutdown(Instant::now() + Duration::from_secs(10))
        .unwrap();
    let before = serde_json::to_value(c.run(&id).unwrap()).unwrap();
    drop(c);

    let new = format!("{}/", root.display());
    let old = format!("{}/", node.join("missions").display());
    for (path, text) in texts(&root) {
        let aged = text
            .replace(
                &format!("{new}relays/hello.relay.toml"),
                &format!("{old}missions/hello.mission.toml"),
            )
            .replace(&new, &old)
            .replace("\"relay_id\"", "\"mission_id\"")
            .replace("\"relay_rev\"", "\"mission_rev\"")
            .replace("\"relay_slug\"", "\"mission_slug\"")
            .replace("\nrelay_id = ", "\nmission_id = ")
            .replace("\nrelay_slug = ", "\nmission_slug = ")
            .replace("\nrelay_rev = ", "\nmission_rev = ");
        let aged = if path.to_string_lossy().ends_with(".bindings.toml") {
            aged.replace("schema = 7", "schema = 6")
        } else {
            aged
        };
        std::fs::write(&path, aged).unwrap();
    }
    std::fs::rename(
        root.join("relays/hello.relay.toml"),
        root.join("relays/hello.mission.toml"),
    )
    .unwrap();
    write(&root.join("relays/old.mission.toml"), OLD_RELAY);
    write(
        &root.join("relays/gone.mission.toml.deleted-archive_1"),
        OLD_RELAY,
    );
    write(&root.join("layout/old.layout.toml"), OLD_LAYOUT);
    write(&root.join("notes/old.notes.toml"), OLD_NOTES);
    std::fs::rename(root.join("relays"), root.join("missions")).unwrap();
    if node.join("agents").exists() {
        std::fs::rename(node.join("agents"), root.join("agents")).unwrap();
    }
    write(
        &root.join("agents/writer.toml"),
        "schema = 1\nid = \"writer\"\nname = \"Writer\"\ninstructions = \"Write.\"\nharness = \"claude-code\"\n",
    );
    write(&node.join("agents/hooks-off.json"), "{}");
    std::fs::rename(&root, node.join("missions")).unwrap();
    (id, before)
}

#[test]
fn an_old_node_folder_moves_into_place_and_reads_as_before() {
    let node = ahjo_testkit::fresh_dir("state-upgrade");
    let (id, before) = old_node(&node);
    let ledger = std::fs::read_to_string(node.join(format!("missions/runs/{id}.ndjson"))).unwrap();
    assert!(ledger.contains("\"mission_id\""), "{ledger}");
    assert!(ledger.contains("/missions/"), "{ledger}");

    Store::upgrade_in(&node).unwrap();

    let root = Store::root_in(&node);
    assert!(!node.join("missions").exists());
    assert!(root.join("relays/hello.relay.toml").is_file());
    assert!(
        root.join("relays/gone.relay.toml.deleted-archive_1")
            .is_file()
    );
    assert!(node.join("agents/writer.toml").is_file());
    assert!(node.join("agents/hooks-off.json").is_file());
    assert!(!root.join("agents").exists());
    // The run records where its files are; a brief it wrote keeps its words.
    let old = format!("{}/", node.join("missions").display());
    for (path, text) in texts(&root.join("runs")) {
        assert!(!text.contains(&old), "{} still names {old}", path.display());
    }

    // The run replays as it was, its files now in relay words.
    let c = Coordinator::open(&root, RunSettings::default(), Box::new(LabExecutor)).unwrap();
    assert_eq!(serde_json::to_value(c.run(&id).unwrap()).unwrap(), before);
    c.shutdown(Instant::now() + Duration::from_secs(10))
        .unwrap();
    drop(c);
    for (path, text) in texts(&root.join("runs")) {
        assert!(!text.contains("mission_"), "{}: {text}", path.display());
    }
    let bindings = std::fs::read_to_string(root.join(format!("runs/{id}.bindings.toml"))).unwrap();
    assert!(bindings.contains("schema = 7"), "{bindings}");

    // A saved relay, its board and its notes read in today's words.
    let store = Store::new(&root);
    let relay = store.read_relay("old").unwrap();
    assert_eq!(relay.schema, 7);
    assert_eq!(relay.steps[0].node, "builder/linux");
    assert!(relay.steps[0].seats[0].lead);
    assert!(!relay.steps[0].seats[1].lead);
    assert_eq!(relay.gates[0].kinds, [GateKind::Human, GateKind::Judge]);
    assert_eq!(relay.limits[0].attempts, Some(2));
    assert_eq!(relay.wires[0].id, "wire_first");
    let saved = std::fs::read_to_string(root.join("relays/old.relay.toml")).unwrap();
    assert!(
        saved.contains("node = \"builder/linux\" # where it ran"),
        "{saved}"
    );
    let layout = store.layout_edit("old").unwrap().layout;
    assert_eq!((layout.schema, layout.cards[0].x), (4, 40));
    let notes = store.notes_edit("old").unwrap().notes;
    assert_eq!(notes.schema, 4);
    assert_eq!(notes.entries[0].target, "relay");
    assert_eq!(
        notes.entries[0].text,
        "The mission's own note stays as written."
    );

    // Done once: a second start finds nothing to move.
    Store::upgrade_in(&node).unwrap();
    std::fs::remove_dir_all(node).unwrap();
}

#[test]
fn an_old_folder_beside_a_new_one_is_left_for_the_operator() {
    let node = ahjo_testkit::fresh_dir("state-upgrade-both");
    write(&node.join("missions/missions/a.mission.toml"), OLD_RELAY);
    write(&node.join("relays/relays/b.relay.toml"), OLD_RELAY);
    let error = Store::upgrade_in(&node).unwrap_err();
    assert_eq!(error.code, "upgrade_failed");
    assert!(node.join("missions/missions/a.mission.toml").is_file());
    assert!(!node.join("relays/relays/a.relay.toml").exists());
    std::fs::remove_dir_all(node).unwrap();
}
