//! Every `/ws` frame kind, encoded from a fixed sample by its real encoder,
//! against `tests/frames.txt`, whose first line is the protocol it was
//! taken at. A frame that changes while `ahjo_core::PROTOCOL` stays fails
//! here: an older node or app would read the new bytes as the old ones
//! (10d5f6bc's send threshold was pasted before every send). The kinds come
//! from `ahjo::AREAS` and `ahjo_core::frame::RESERVED`, as `ahjo kinds`
//! lists them, so a kind with no sample fails too.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use ahjo_core::commands::View;
use ahjo_core::fleet::{self, Peer};
use ahjo_core::frame::{RESERVED, channel};
use ahjo_core::{Hello, PROTOCOL, view};
use serde_json::json;

/// Set to rewrite `tests/frames.txt` at today's protocol.
const BLESS: &str = "AHJO_BLESS_FRAMES";
const REGENERATE: &str = "AHJO_BLESS_FRAMES=1 cargo nextest run -p ahjo --test frames";

/// Kinds an area or the node holds but nothing sends: retired frames and
/// room in a range.
const UNUSED: &[u8] = &[
    // terminals: a session's launch, kill, seen and rename, their answer
    // and the mouse, which are commands now.
    0x17, 0x18, 0x1e, 0x1f, 0x25, 0x2b, //
    // harness: its range beyond watch and report.
    0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f,
    // view control: its range beyond shown, done and do.
    0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf,
];

/// One sample per frame shape, each through the encoder its sender calls.
fn samples() -> Vec<(&'static str, Vec<u8>)> {
    use ahjo_terminals_contract as terminals;
    let sessions = vec![terminals::Session {
        node: String::new(),
        id: "$3".into(),
        name: "work \"a\"".into(),
        user: Some("alice".into()),
        panes: vec![terminals::Pane {
            id: 7,
            cols: 80,
            rows: 24,
            command: Some("claude".into()),
            waiting: Some("Proceed?".into()),
        }],
        seat: Some(terminals::SizingPane::Mine),
        windows: Some(2),
        foreign: Some(1),
        pinned: Some(false),
        mouse: Some(true),
        command: Some("claude".into()),
        cwd: Some("/srv/a".into()),
        active: Some(true),
        last: Some(1500),
        event: Some(terminals::AgentEvent {
            kind: terminals::EventKind::NeedsInput,
            at: 9,
            seen: false,
            summary: "May I?".into(),
        }),
    }];
    let launcher = terminals::Launcher {
        harnesses: vec![terminals::Harness {
            id: "claude".into(),
            command: "claude".into(),
            flags: "--model x".into(),
        }],
        folders: vec!["~".into()],
        cols: 200,
        rows: 50,
        users: vec!["alice".into()],
        notify_off: Some("no hooks".into()),
        home: Some("/home/u".into()),
    };
    let send = |above| terminals::Up::Send {
        pane: 7,
        id: 11,
        enter: true,
        ready: false,
        above,
        text: "go".into(),
    };
    let reading = ahjo_host_contract::Reading {
        at: 1000,
        cpu: Some(12.5),
        uptime: Some(60),
        ..Default::default()
    };
    let host_event = ahjo_host_contract::Event {
        at: 7,
        kind: "peer".into(),
        failure: true,
        text: "rig went away".into(),
    };
    let run = ahjo_relays_contract::RunProjection {
        run_id: "r1".into(),
        status: "running".into(),
        r#final: false,
        resume_allowed: true,
        epoch: 1,
        resume_policy: String::new(),
        block_code: String::new(),
        relay_slug: "hello".into(),
        relay_id: "relay_1".into(),
        relay_rev: 2,
        input_card_id: "card_in".into(),
        issue: "ahjo-1".into(),
        cwd: "/srv/a".into(),
        repository: "/srv/a".into(),
        base: "main".into(),
        request_id: String::new(),
        context_paths: vec![],
        rerun_of: String::new(),
        inputs: vec![],
        outputs: vec![],
        event_count: 3,
        started_by: "u".into(),
        started_at: "2026-12-03T10:00:00Z".into(),
        updated_at: "2026-12-03T10:01:00Z".into(),
        ended_by: String::new(),
        waiting_gates: vec![],
        events: vec![],
    };
    vec![
        // The node's own.
        (
            "hello",
            Hello {
                node: "0123abcd".into(),
                device: "rig".into(),
                environment: "wsl".into(),
                version: "1.2.3".into(),
                protocol: PROTOCOL,
                off: vec!["relays".into()],
            }
            .encode(),
        ),
        (
            "nodes",
            fleet::nodes(&[Peer {
                node: "0123abcd".into(),
                device: "rig".into(),
                environment: "wsl".into(),
                version: "1.2.3".into(),
                protocol: PROTOCOL,
                state: "online".into(),
                address: "100.64.0.1:7777".into(),
            }]),
        ),
        ("nodes on", fleet::nodes_on()),
        (
            "view shown",
            view::shown(&View {
                page: Some("sessions".into()),
            }),
        ),
        (
            "view done",
            view::done(4, &json!({ "ok": true, "view": { "page": "sessions" } })),
        ),
        (
            "view do",
            view::command(4, &json!({ "do": "open", "page": "sessions" })),
        ),
        // terminals, up.
        (
            "subscribe",
            terminals::encode_up(&terminals::Up::Subscribe(7)),
        ),
        (
            "unsubscribe",
            terminals::encode_up(&terminals::Up::Unsubscribe(7)),
        ),
        (
            "input",
            terminals::encode_up(&terminals::Up::Input(7, b"ls\r".to_vec())),
        ),
        (
            "claim",
            terminals::encode_up(&terminals::Up::Claim(7, 200, 50)),
        ),
        ("release", terminals::encode_up(&terminals::Up::Release(7))),
        ("send", terminals::encode_up(&send(None))),
        ("send above", terminals::encode_up(&send(Some(16384)))),
        (
            "overview",
            terminals::encode_up(&terminals::Up::Overview(true)),
        ),
        (
            "search",
            terminals::encode_up(&terminals::Up::Search {
                id: 5,
                query: "error".into(),
            }),
        ),
        (
            "history of",
            terminals::encode_up(&terminals::Up::History { pane: 7, id: 6 }),
        ),
        // terminals, down.
        ("sessions", terminals::sessions(&sessions)),
        ("launcher", terminals::launcher(&launcher)),
        ("screen", terminals::screen(7, 80, 24, b"\x1b[Hhi")),
        ("output", terminals::output(7, b"hi")),
        ("pane gone", terminals::pane_gone(7)),
        (
            "delivered",
            terminals::delivered(7, 11, terminals::Outcome::Unknown),
        ),
        ("thumbnail", terminals::thumbnail(7, 80, 2, "a\nb")),
        (
            "match",
            terminals::found(5, 7, 120, &["a".into(), "error".into(), "b".into()]),
        ),
        ("searched", terminals::searched(5, 1, 3, true)),
        ("history", terminals::history(6, 7, Some("a\nb"))),
        (
            "claim refused",
            terminals::claim_refused(7, "held by another client"),
        ),
        // host.
        ("host on", ahjo_host_contract::encode_on(true)),
        (
            "host state",
            ahjo_host_contract::state(&ahjo_host_contract::State {
                facts: ahjo_host_contract::Facts {
                    os: Some("Linux".into()),
                    ..Default::default()
                },
                minutes: vec![ahjo_host_contract::Point::of(&reading)],
                latest: Some(reading.clone()),
                events: vec![host_event.clone()],
            }),
        ),
        ("host reading", ahjo_host_contract::reading(&reading)),
        ("host event", ahjo_host_contract::event(&host_event)),
        // harness.
        ("harness watch", channel(ahjo_harness_contract::WATCH, true)),
        (
            "harness report",
            ahjo_harness_contract::report(&ahjo_harness_contract::Report {
                home_dir: "/home/u".into(),
                folders: vec![ahjo_harness_contract::Folder {
                    id: "skills".into(),
                    path: "~/skills".into(),
                }],
                ..Default::default()
            }),
        ),
        // issue.
        ("issue snapshot", {
            use ahjo_issue_contract::{ProjectView, RepoView, Snapshot};
            ahjo_issue_contract::snapshot(&Snapshot {
                projects: vec![ProjectView::Github(RepoView {
                    name: "owner/repo".into(),
                    synced: Some(1),
                    ..Default::default()
                })],
                refreshed: 2,
            })
        }),
        ("issue watch", channel(ahjo_issue_contract::WATCH, true)),
        ("issue refresh", ahjo_issue_contract::refresh()),
        // relays.
        (
            "relays snapshot",
            ahjo_relays_contract::snapshot(&ahjo_relays_contract::RelaySnapshot {
                relays: vec![ahjo_relays_contract::RelayListing {
                    slug: "hello".into(),
                    id: "relay_1".into(),
                    title: "Hello".into(),
                    rev: Some(2),
                    steps: 3,
                    broken: None,
                }],
            }),
        ),
        ("runs snapshot", ahjo_relays_contract::runs_snapshot(&[run])),
        (
            "run changed",
            ahjo_relays_contract::run_changed(&ahjo_relays_contract::RunChange {
                run_id: "r1".into(),
                status: "done".into(),
                r#final: true,
            }),
        ),
        ("relays watch", channel(ahjo_relays_contract::WATCH, true)),
        (
            "runs watch",
            channel(ahjo_relays_contract::WATCH_RUNS, true),
        ),
        (
            "run changes watch",
            channel(ahjo_relays_contract::WATCH_RUN_CHANGES, true),
        ),
        // scheduled.
        ("scheduled changed", ahjo_scheduled_contract::changed()),
        (
            "scheduled watch",
            channel(ahjo_scheduled_contract::WATCH, true),
        ),
    ]
}

/// The samples as the snapshot writes them, one per line: name, tab, then
/// the bytes, printable ASCII as it is, a backslash doubled and any other
/// byte as `\xNN`.
fn written(samples: &[(&str, Vec<u8>)]) -> String {
    let mut out = String::new();
    for (name, bytes) in samples {
        out.push_str(name);
        out.push('\t');
        for &byte in bytes {
            match byte {
                b'\\' => out.push_str("\\\\"),
                0x20..=0x7e => out.push(char::from(byte)),
                _ => write!(out, "\\x{byte:02x}").unwrap(),
            }
        }
        out.push('\n');
    }
    out
}

#[test]
fn every_declared_kind_has_a_sample() {
    let samples = samples();
    let names: BTreeSet<&str> = samples.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.len(), samples.len(), "two samples share a name");
    let sampled: BTreeSet<u8> = samples.iter().map(|(_, bytes)| bytes[0]).collect();
    for kind in UNUSED {
        assert!(
            !sampled.contains(kind),
            "kind {kind:#04x} has a sample and is listed as unused in tests/frames.rs"
        );
    }
    let declared = RESERVED
        .iter()
        .map(|(owner, kinds)| (*owner, *kinds))
        .chain(ahjo::AREAS.iter().map(|area| (area.name, area.kinds)));
    for (owner, kinds) in declared {
        for kind in kinds.iter().flat_map(|range| range.clone()) {
            assert!(
                sampled.contains(&kind) || UNUSED.contains(&kind),
                "frame kind {kind:#04x} of {owner} has no sample: add one to samples() in \
                 bin/ahjo/tests/frames.rs, through the encoder its sender calls, or list it \
                 in UNUSED there if nothing sends it"
            );
        }
    }
}

#[test]
fn no_frame_changed_without_a_protocol_bump() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frames.txt");
    let now = written(&samples());
    if std::env::var_os(BLESS).is_some() {
        std::fs::write(&path, format!("protocol {PROTOCOL}\n{now}")).unwrap();
        return;
    }
    let taken = std::fs::read_to_string(&path).unwrap_or_default();
    let (first, then) = taken.split_once('\n').unwrap_or(("", ""));
    let at: Option<u32> = first.strip_prefix("protocol ").and_then(|n| n.parse().ok());
    if then != now {
        let was: BTreeSet<&str> = then.lines().collect();
        let is: BTreeSet<&str> = now.lines().collect();
        let mut changed = String::new();
        for line in was.difference(&is) {
            writeln!(changed, "  was: {line}").unwrap();
        }
        for line in is.difference(&was) {
            writeln!(changed, "  now: {line}").unwrap();
        }
        match at == Some(PROTOCOL) {
            true => panic!(
                "a /ws frame changed; bump ahjo_core::PROTOCOL and regenerate with {REGENERATE}\n\
                 {changed}"
            ),
            false => panic!(
                "the frames changed since tests/frames.txt was taken at {first:?}; with \
                 ahjo_core::PROTOCOL at {PROTOCOL}, regenerate with {REGENERATE}\n{changed}"
            ),
        }
    }
    assert_eq!(
        at,
        Some(PROTOCOL),
        "tests/frames.txt was taken at {first:?} and ahjo_core::PROTOCOL is {PROTOCOL}: \
         regenerate with {REGENERATE}"
    );
}
