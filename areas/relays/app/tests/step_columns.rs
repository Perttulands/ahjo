#![cfg(unix)]
//! A step's panel on a finished run shows how its attempt worked: what
//! came in, the brief as sent and what it gave, each a link (desk AH56).
use ahjo_app_kit::{Ask, Host, Mounted, Page, ask::Answers, mount};
use ahjo_core::NodeId;
use ahjo_node_kit::{Built, Listing, Setup};
use ahjo_relay_engine::LabExecutor;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::{node::Node, sessions};
use gpui::{App, Context, IntoElement, ParentElement, TestAppContext, Window, div};
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// What the toy Files page was asked to open, in this test's app.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<Ask>>>);
impl gpui::Global for Asked {}
struct ToyFiles(Asked);
impl gpui::Render for ToyFiles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child("Files")
    }
}
impl Page for ToyFiles {
    const ID: &'static str = "toy-files";
    const TITLE: &'static str = "Files";
    const ANSWERS: &'static [Answers] = &[Answers::OpenPath];
    fn answer(&mut self, ask: Ask, _: &'static str, _: &mut Window, _: &mut Context<Self>) {
        self.0.0.lock().unwrap().push(ask);
    }
}
fn toy_files(host: Host, window: &mut Window, cx: &mut App) -> Mounted {
    let asked = cx.global::<Asked>().clone();
    mount(host, window, cx, |_, _, _| ToyFiles(asked))
}
fn build(setup: &Setup) -> anyhow::Result<Built> {
    ahjo_relays::build_with_executor(setup, Some(Box::new(LabExecutor)))
}
const RELAYS: Listing = Listing {
    build: &build,
    ..ahjo_relays::LISTING
};
/// A one-step relay given a folder and a text, its goal placing the text.
const RELAY: &str = r#"schema = 9
id = "msn_told"
slug = "told"
title = "Told"
rev = 1

[[input_card]]
id = "inp_told"
title = "Intended change"
goal = "Change a project"
inputs = [{name="project",kind="folder",required=true},{name="change",kind="text",required=true}]

[[step]]
id = "fmn_work"
formation = "solo"
title = "Work"
input = [{id="port_in",label="Change"}]
output = [{id="port_out",label="Result"}]
seat = [{id="seat_work",label="Worker",harness="openai-codex",effort="medium"}]
[step.brief]
goal = "Desired outcome: {change}"

[[end]]
id = "end_done"
title = "Done"
outcome = "done"

[[wire]]
id = "edge_start"
from = "inp_told:out"
to = "fmn_work:port_in"

[[wire]]
id = "edge_done"
from = "fmn_work:port_out"
to = "end_done:in"
"#;
struct Fixture {
    run: String,
    project: String,
}
fn start() -> Served<Fixture> {
    serve(move || async move {
        let node = Node::start(&[sessions::LISTING, ahjo_issue::LISTING, RELAYS], "")
            .await
            .unwrap();
        let dir = node.dir().join("relays/relays");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("told.relay.toml"), RELAY).unwrap();
        let project = node.dir().to_string_lossy().into_owned();
        let result = node
            .call(
                "relay_run",
                json!({"relay":"told","input":"inp_told","cwd":node.dir(),
                    "inputs":{"project":project,"change":"Fix the leak"}}),
            )
            .await
            .unwrap();
        let run = result["run_id"].as_str().unwrap().to_owned();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let answer = node.call("run_show", json!({"run":run})).await.unwrap();
            let state = &answer["state"];
            if state["final"] == true || state["status"] == "blocked" {
                assert_eq!(state["status"], "succeeded", "{state}");
                break;
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // The goal holds the change, so the routed input points there
        // instead of repeating it (ahjo-zxpf), in a lab brief too.
        let brief = std::fs::read_to_string(find(node.dir(), "brief-seat_work.md")).unwrap();
        assert!(brief.contains("Desired outcome: Fix the leak"), "{brief}");
        assert!(brief.contains("change: see the goal above"), "{brief}");
        Started::new(node, Fixture { run, project })
    })
}
/// The file named `name` under `dir`.
fn find(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.file_name().is_some_and(|n| n == name) {
                return path;
            }
        }
    }
    panic!("no {name} under {}", dir.display())
}
fn shows(cx: &mut gpui::VisualTestContext, selector: &str) -> bool {
    cx.debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
        .is_some()
}

#[gpui::test]
fn a_steps_attempt_shows_what_came_in_what_it_was_told_and_what_it_gave(cx: &mut TestAppContext) {
    let asked = Asked::default();
    cx.update(|cx| cx.set_global(asked.clone()));
    let running = start();
    cx.executor().allow_parking();
    cx.update(|cx| {
        ahjo_app_shell::prepare(cx);
        cx.set_app_identity("io.ahjo.step-columns-test", "Ahjo step columns test");
    });
    let settings = std::env::temp_dir()
        .join(format!("ahjo-step-columns-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let url = running.url.clone();
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_relays_app::build, toy_files],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    shell.update(cx, |shell, cx| {
        Host::new(shell.hub())
            .for_page("test", &[])
            .ask(
                Ask::Reveal {
                    what: "run".into(),
                    id: running.run.clone(),
                    node: Some(NodeId(running.id.clone())),
                    part: None,
                    beside: false,
                },
                cx,
            )
            .unwrap()
    });
    until(cx, "the run's view", |cx| shows(cx, "run-graph"));
    click(cx, "run-graph");
    until(cx, "the run's board", |cx| shows(cx, "relay-card-fmn_work"));
    click(cx, "relay-card-fmn_work");
    // Its details card leads to the long reading in the panel.
    until(cx, "the step's card", |cx| shows(cx, "run-details-open"));
    click(cx, "run-details-open");
    // Its one attempt: the run's two inputs came in from the input card,
    // the brief is the seat's own, and the result went to the end.
    let at = "fmn_work/1";
    until(cx, "how the attempt worked", |cx| {
        shows(cx, &format!("run-came-in-{at}"))
            && shows(cx, &format!("run-told-{at}"))
            && shows(cx, &format!("run-gave-{at}"))
    });
    assert!(
        shows(cx, &format!("run-text-{at}/in/1")),
        "the change came in"
    );
    assert!(
        shows(cx, &format!("run-out-to-{at}/out/0-0")),
        "it went to Done"
    );
    // The brief's frame is folded; a click shows it.
    let frame = format!("run-brief-{at}/brief/seat_work/0");
    assert!(!shows(cx, &frame), "Ahjo's frame starts folded");
    click(cx, &format!("run-fold-{at}/brief/seat_work/frame"));
    until(cx, "the frame opened", |cx| shows(cx, &frame));
    // The folder that came in opens beside the board.
    click(cx, &format!("run-open-{at}/in/0"));
    until(cx, "the folder asked open", |_| {
        !asked.0.lock().unwrap().is_empty()
    });
    assert_eq!(
        asked.0.lock().unwrap().last().unwrap(),
        &Ask::OpenPath {
            node: NodeId(running.id.clone()),
            path: running.project.clone(),
            beside: true,
        }
    );
    // The brief as sent is a file on the node, and opens beside too.
    click(cx, &format!("run-open-brief-{at}/seat_work"));
    until(cx, "the brief asked open", |_| {
        matches!(asked.0.lock().unwrap().last(),
            Some(Ask::OpenPath { path, beside: true, .. }) if path.ends_with("brief-seat_work.md"))
    });
    // Where it came from opens in the panel: the run's input card, with
    // what the run was given.
    click(cx, &format!("run-in-from-{at}/in/0"));
    until(cx, "the input card's panel", |cx| {
        shows(cx, "run-given-change: Fix the leak")
    });
}
