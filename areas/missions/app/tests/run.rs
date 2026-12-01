#![cfg(unix)]
mod common;
use ahjo_app_kit::{Ask, Host, Mounted, Page, link::client::LinkState, mount};
use ahjo_core::NodeId;
use ahjo_mission_engine::{ExecutionSink, Executor, LabExecutor, StepExecution, StepResult};
use ahjo_node_kit::{Built, Listing, NodeClient, Setup};
use ahjo_term::Sessions;
use ahjo_testkit::app::{Served, Started, serve, until};
use ahjo_testkit::{
    node::Node,
    sessions::{self, FakeSessions},
};
use gpui::ParentElement;
use gpui::{
    App, Context, IntoElement, Modifiers, SystemNotificationResponse, TestAppContext,
    VisualTestContext, Window, point, px,
};
use serde_json::json;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

static FAIL_GATE_READ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WATCHES: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
struct ObservedArea(Arc<dyn ahjo_node_kit::Area>);
struct ObservedChannel(Box<dyn ahjo_node_kit::Channel>);
impl ahjo_node_kit::Channel for ObservedChannel {
    fn receive(&mut self, frame: Vec<u8>) -> ahjo_node_kit::BoxFuture<'_, ()> {
        WATCHES.lock().unwrap().push(frame.clone());
        self.0.receive(frame)
    }
    fn next(&mut self) -> ahjo_node_kit::BoxFuture<'_, Option<Vec<u8>>> {
        self.0.next()
    }
}
impl ahjo_node_kit::Area for ObservedArea {
    fn routes(&self) -> axum::Router {
        self.0.routes()
    }
    fn commands(&self) -> Vec<ahjo_node_kit::Command> {
        self.0
            .commands()
            .into_iter()
            .map(|mut command| {
                if command.name == "run_show" {
                    let original = command.call.clone();
                    command.call = Arc::new(move |args| {
                        if FAIL_GATE_READ.load(std::sync::atomic::Ordering::SeqCst) {
                            Box::pin(async {
                                Err(ahjo_core::Error::new(
                                    "test_gate_read",
                                    "test gate read failure",
                                ))
                            })
                        } else {
                            original(args)
                        }
                    });
                }
                command
            })
            .collect()
    }
    fn channel(&self, client: ahjo_node_kit::Client) -> Option<Box<dyn ahjo_node_kit::Channel>> {
        self.0
            .channel(client)
            .map(|channel| Box::new(ObservedChannel(channel)) as Box<dyn ahjo_node_kit::Channel>)
    }
    fn stop(&self) -> ahjo_node_kit::BoxFuture<'_, ()> {
        self.0.stop()
    }
}
struct Other;
impl gpui::Render for Other {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div().child("Other page")
    }
}
impl Page for Other {
    const ID: &'static str = "other";
    const TITLE: &'static str = "Other";
}
fn other(host: Host, window: &mut Window, cx: &mut App) -> Mounted {
    mount(host, window, cx, |_, _, _| Other)
}

static FAKE: Mutex<Option<Arc<FakeSessions>>> = Mutex::new(None);
/// These tests share `FAKE`, `RELEASE`, `WATCHES` and `FAIL_GATE_READ`, so
/// they take turns: under `cargo test` they run as threads of one process,
/// and a second test would replace the first one's fakes and channel.
/// (nextest gives each test its own process.)
static TURN: Mutex<()> = Mutex::new(());
static RELEASE: Mutex<Option<mpsc::Receiver<()>>> = Mutex::new(None);
struct FakeSeatLab {
    runtime: tokio::runtime::Handle,
}
impl Executor for FakeSeatLab {
    fn execute_step(
        &self,
        execution: StepExecution,
        sink: ExecutionSink,
    ) -> Result<StepResult, ahjo_core::Error> {
        let sessions = FAKE.lock().unwrap().clone().expect("fake Sessions");
        let id = sessions.add(&format!("seat-{}", execution.step.id));
        self.runtime
            .block_on(async {
                let pane = sessions.active_pane(&id).await?;
                sessions
                    .deliver(pane, execution.input_text.clone(), true)
                    .await?;
                Ok::<_, anyhow::Error>(())
            })
            .map_err(|e| ahjo_core::Error::new("test", e.to_string()))?;
        let receiver = RELEASE.lock().unwrap().take().expect("release receiver");
        receiver
            .recv_timeout(Duration::from_secs(20))
            .expect("test releases step");
        LabExecutor.execute_step(execution, sink)
    }
}
fn build(setup: &Setup) -> anyhow::Result<Built> {
    let built = ahjo_missions::build_with_executor(
        setup,
        Some(Box::new(FakeSeatLab {
            runtime: tokio::runtime::Handle::current(),
        })),
    )?;
    Ok(match built {
        Built::Now(area) => Built::Now(Arc::new(ObservedArea(area))),
        Built::Then(finish) => Built::Then(Box::new(move |provided| {
            Ok(Arc::new(ObservedArea(finish(provided)?)))
        })),
    })
}
const MISSIONS: Listing = Listing {
    build,
    ..ahjo_missions::LISTING
};
fn start(required_journey: bool) -> Served<std::path::PathBuf> {
    serve(move || async move {
        let node = Node::start(&[sessions::LISTING, ahjo_issue::LISTING, MISSIONS], "")
            .await
            .unwrap();
        *FAKE.lock().unwrap() = Some(node.fake_sessions());
        let dir = node.dir().join("missions/missions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("gated.mission.toml"),
            include_str!("fixtures/gated.mission.toml"),
        )
        .unwrap();
        std::fs::write(
            dir.join("admission-findings.mission.toml"),
            include_str!("fixtures/admission-findings.mission.toml"),
        )
        .unwrap();
        if required_journey {
            let journey = include_str!("fixtures/gated.mission.toml")
                .replace("msn_gated", "msn_required_journey")
                .replace("slug = \"gated\"", "slug = \"required-journey\"")
                .replace("title = \"Gated\"", "title = \"Required journey\"")
                .replace(
                    "goal = \"Deliver the brief\"",
                    "goal = \"Deliver the brief\"\ninputs = [{ name = \"zeta\", kind = \"text\", required = true, description = \"Describe the project and its intended result. Include the details that the person starting the mission needs to make this input clear.\" }, { name = \"alpha\", kind = \"text\", required = true, description = \"Describe the change, including its constraints and the evidence needed to tell whether the result is complete.\" }]",
                );
            std::fs::write(dir.join("required-journey.mission.toml"), journey).unwrap();
        }
        let node_dir = node.dir().to_owned();
        Started::new(node, node_dir).then(|| *FAKE.lock().unwrap() = None)
    })
}
fn click(cx: &mut VisualTestContext, selector: &str) {
    // Aim at the frame the click lands on: draw what changed since the
    // last frame first, so a head that just grew is not aimed at stale.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let at = cx
        .debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
        .expect(selector)
        .center();
    cx.simulate_click(at, Modifiers::none());
}
#[gpui::test]
fn starts_a_run_sees_active_step_answers_gate_and_shows_admission_findings(
    cx: &mut TestAppContext,
) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (release, receiver) = mpsc::channel();
    *RELEASE.lock().unwrap() = Some(receiver);
    let running = start(false);
    let settings = std::env::temp_dir()
        .join(format!("ahjo-missions-run-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    cx.executor().allow_parking();
    cx.update(|cx| {
        ahjo_app_shell::prepare(cx);
        cx.set_app_identity("io.ahjo.test", "Ahjo test");
    });
    let (url, path) = (running.url.clone(), settings.clone());
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_missions_app::build, other],
            Some(url),
            Some(path),
            window,
            cx,
        )
    });
    // The Harness library asks to open a mission before its list has arrived.
    shell.update(cx, |s, cx| {
        let host = Host::new(s.hub()).for_page("harness", &[]);
        host.ask(
            Ask::Reveal {
                what: "mission".into(),
                id: "gated".into(),
                node: Some(NodeId(running.id.clone())),
                part: None,
                beside: false,
            },
            cx,
        )
        .unwrap();
    });
    until(cx, "link", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    until(cx, "mission on its board", |cx| {
        cx.debug_bounds("mission-card-fmn_work").is_some()
    });
    // A step chosen on the board opens its editor beside it, where Start
    // stays in the head.
    click(cx, "mission-card-fmn_work");
    until(cx, "step editor", |cx| {
        cx.debug_bounds("step-goal").is_some()
    });
    assert!(
        shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    click(cx, "step-goal");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("Temporary");
    cx.run_until_parked();
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("Do the work");
    cx.run_until_parked();
    assert!(
        shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("Deliver reviewed work");
    cx.run_until_parked();
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    click(cx, "prepare-run");
    cx.run_until_parked();
    assert!(cx.debug_bounds("run-input-brief").is_none());
    assert!(cx.debug_bounds("step-goal").is_some());
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.debug_bounds("close-guard").is_some());
    click(cx, "close-stay");
    // A reveal cannot discard the draft; it is fulfilled after saving.
    shell.update(cx, |s, cx| {
        Host::new(s.hub())
            .for_page("test", &[])
            .ask(
                Ask::Reveal {
                    what: "mission".into(),
                    id: "gated".into(),
                    node: None,
                    part: Some("fmn_work".into()),
                    beside: false,
                },
                cx,
            )
            .unwrap();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("step-goal").is_some());
    click(cx, "step-save");
    until(cx, "saved step", |cx| {
        cx.debug_bounds("step-goal").is_none()
    });
    until(cx, "queued mission reveal", |cx| {
        cx.debug_bounds("mission-reveal-fmn_work").is_some()
    });
    assert!(
        shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    let client_runtime = tokio::runtime::Runtime::new().unwrap();
    client_runtime.block_on(async {
        let client = NodeClient::new(Some(&format!("{}/", running.url))).unwrap();
        let mission = common::call(
            &client,
            "mission_show",
            serde_json::json!({"mission":"gated","full":true}),
        )
        .await
        .unwrap();
        assert_eq!(
            mission["mission"]["step"][0]["brief"]["goal"],
            "Deliver reviewed work"
        );
    });
    click(cx, "prepare-run");
    until(cx, "brief field", |cx| {
        cx.debug_bounds("run-input-brief").is_some()
    });
    click(cx, "run-cancel");
    until(cx, "start cancelled", |cx| {
        cx.debug_bounds("run-input-brief").is_none()
    });
    click(cx, "prepare-run");
    until(cx, "brief reopened", |cx| {
        cx.debug_bounds("run-input-brief").is_some()
    });
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    cx.run_until_parked();
    // Context paths wait behind one line with the other rarely needed fields.
    click(cx, "run-start-more");
    cx.run_until_parked();
    let footer = cx.debug_bounds("run-start-actions").unwrap();
    let start = cx.debug_bounds("run-start").unwrap();
    let cancel = cx.debug_bounds("run-cancel").unwrap();
    assert!(start.center().y >= footer.origin.y && cancel.center().y >= footer.origin.y);
    let paths = cx.debug_bounds("run-context-paths").unwrap();
    assert!(paths.origin.y + paths.size.height <= footer.origin.y);
    cx.simulate_resize(gpui::size(px(800.), px(600.)));
    cx.run_until_parked();
    let footer = cx.debug_bounds("run-start-actions").unwrap();
    assert!(footer.origin.y + footer.size.height <= px(600.));
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    cx.run_until_parked();
    click(cx, "run-input-brief");
    cx.simulate_input("hello");
    cx.run_until_parked();
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    click(cx, "run-start");
    until(cx, "active step", |cx| {
        cx.debug_bounds("run-step-fmn_work-running").is_some()
            && cx.debug_bounds("run-sentence-running Work").is_some()
    });
    for _ in 0..8 {
        let y = f32::from(cx.debug_bounds("run-abort").unwrap().center().y);
        if (100. ..800.).contains(&y) {
            break;
        }
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(700.), px(500.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px((500. - y).clamp(-400., 400.)))),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        cx.run_until_parked();
    }
    click(cx, "run-abort");
    until(cx, "stop confirmation", |cx| {
        cx.debug_bounds("stop-run").is_some()
    });
    // It stands beside Stop, over or under it, not in the window's middle.
    let abort = cx.debug_bounds("run-abort").unwrap();
    let form = cx.debug_bounds("stop-run").unwrap();
    assert!(
        (form.top() >= abort.bottom() && form.top() - abort.bottom() < px(16.))
            || (form.bottom() <= abort.top() && abort.top() - form.bottom() < px(16.)),
        "{form:?} beside {abort:?}"
    );
    assert!(form.left() <= abort.right() && form.right() >= abort.left());
    click(cx, "stop-reason");
    cx.simulate_input("Checking the stop dialog");
    click(cx, "stop-keep");
    until(cx, "stop dismissed", |cx| {
        cx.debug_bounds("stop-run").is_none()
    });
    let run_id = client_runtime.block_on(async {
        let client = NodeClient::new(Some(&format!("{}/", running.url))).unwrap();
        let runs = common::call(&client, "run_list", json!({})).await.unwrap();
        runs["runs"][0]["run_id"].as_str().unwrap().to_owned()
    });
    shell.update(cx, |s, cx| {
        let host = Host::new(s.hub()).for_page("test", &[]);
        host.ask(
            Ask::Reveal {
                what: "run".into(),
                id: run_id.clone(),
                node: Some(NodeId(running.id.clone())),
                part: Some("fmn_work".into()),
                beside: false,
            },
            cx,
        )
        .unwrap();
    });
    until(cx, "revealed run step", |cx| {
        cx.debug_bounds("run-reveal-fmn_work").is_some()
    });
    click(cx, "tab-other");
    until(
        cx,
        "mission list channel off while run channel stays on",
        |_| {
            let frames = WATCHES.lock().unwrap();
            frames
                .iter()
                .any(|frame| frame.as_slice() == [ahjo_missions_contract::WATCH, 0])
                && frames
                    .iter()
                    .any(|frame| frame.as_slice() == [ahjo_missions_contract::WATCH_RUNS, 1])
        },
    );
    assert!(
        !WATCHES
            .lock()
            .unwrap()
            .iter()
            .any(|frame| frame.as_slice() == [ahjo_missions_contract::WATCH_RUNS, 0])
    );
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.deactivate_window();
    assert!(!cx.update(|window, _| window.is_window_active()));
    FAIL_GATE_READ.store(true, std::sync::atomic::Ordering::SeqCst);
    release.send(()).unwrap();
    until(cx, "hidden missions count", |cx| {
        cx.debug_bounds("missions-count-1").is_some()
    });
    assert!(cx.debug_bounds("tab-label-Missions").is_some());
    until(cx, "desktop notification", |cx| {
        !cx.shown_system_notifications().is_empty()
    });
    assert_eq!(cx.shown_system_notifications().len(), 1);
    let tag = cx.shown_system_notifications()[0].tag.clone();
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag,
        action_id: None,
    });
    until(cx, "needs-you group", |cx| {
        cx.debug_bounds("needs-you-group").is_some()
    });
    let group = cx.debug_bounds("needs-you-group").unwrap();
    let row_selector = Box::leak(format!("run-row-{run_id}").into_boxed_str());
    let row = cx.debug_bounds(row_selector).unwrap();
    assert!(row.origin.y > group.origin.y);
    let mission_selector = Box::leak(format!("mission-{}-gated", running.id).into_boxed_str());
    let mission = cx.debug_bounds(mission_selector).unwrap();
    assert!(row.origin.y < mission.origin.y);
    until(cx, "human gate", |cx| cx.debug_bounds("run-gate").is_some());
    assert!(cx.debug_bounds("run-mission-Gated").is_some());
    assert!(cx.debug_bounds("gate-title-Review").is_some());
    until(cx, "waiting sentence", |cx| {
        cx.debug_bounds("run-sentence-waiting for you at Review")
            .is_some()
    });
    until(cx, "gate read failure", |cx| {
        cx.debug_bounds("gate-retry").is_some()
    });
    click(cx, "gate-response");
    cx.simulate_input("Approved after review");
    FAIL_GATE_READ.store(false, std::sync::atomic::Ordering::SeqCst);
    click(cx, "gate-retry");
    until(cx, "gate request", |cx| {
        cx.debug_bounds("gate-request-loaded").is_some()
    });
    assert!(cx.debug_bounds("gate-source-Work").is_some());
    assert!(
        cx.debug_bounds("gate-question-Review the result and decide whether to approve it.")
            .is_some()
    );
    assert!(cx.debug_bounds("gate-input-quote").is_some());
    cx.run_until_parked();
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    click(cx, "gate-pass");
    until(cx, "count cleared", |cx| {
        cx.debug_bounds("missions-count-1").is_none()
    });
    assert_eq!(cx.shown_system_notifications().len(), 1);
    until(cx, "run finished", |cx| {
        cx.debug_bounds("run-step-end_done-done").is_some()
            || cx.debug_bounds("run-finished-succeeded").is_some()
    });
    // No repository, so nothing to land; a finished run can still be sent.
    assert!(cx.debug_bounds("run-land").is_none());
    assert!(cx.debug_bounds("run-send").is_some());
    until(cx, "gate response under its step", |cx| {
        cx.debug_bounds("run-verdict-Approved after review")
            .is_some()
    });
    until(cx, "gate response saved", |cx| {
        shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    });
    click(cx, "run-again");
    until(cx, "start form for the same mission", |cx| {
        cx.debug_bounds("run-start").is_some()
    });
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty(),
        "Run again carries the finished run's inputs into the start form"
    );
    click(cx, "run-cancel");
    until(cx, "start form closed", |cx| {
        cx.debug_bounds("run-start").is_none()
    });
    shell.update(cx, |s, cx| {
        Host::new(s.hub())
            .for_page("test", &[])
            .ask(
                Ask::Reveal {
                    what: "run".into(),
                    id: run_id.clone(),
                    node: Some(NodeId(running.id.clone())),
                    part: None,
                    beside: false,
                },
                cx,
            )
            .unwrap();
    });
    // Start next offers the missions to start from what the run produced.
    // The head settles once the mission has loaded (Run again joins it).
    until(cx, "the run's next", |cx| {
        cx.debug_bounds("run-next").is_some() && cx.debug_bounds("run-again").is_some()
    });
    click(cx, "run-next");
    cx.run_until_parked();
    until(cx, "missions to use it in", |cx| {
        cx.debug_bounds("menu-label-Gated").is_some()
    });
    click(cx, "menu-label-Gated");
    until(cx, "start form holding the output", |cx| {
        cx.debug_bounds("run-start").is_some()
    });
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty(),
        "the output fills the next mission's first input"
    );
    click(cx, "run-cancel");
    until(cx, "start form closed again", |cx| {
        cx.debug_bounds("run-start").is_none()
    });
    shell.update(cx, |s, cx| {
        Host::new(s.hub())
            .for_page("test", &[])
            .ask(
                Ask::Reveal {
                    what: "mission".into(),
                    id: "gated".into(),
                    node: None,
                    part: None,
                    beside: false,
                },
                cx,
            )
            .unwrap();
    });
    // A note on the whole mission is written from the mission's menu, at
    // the head of Activity.
    until(cx, "the mission's menu", |cx| {
        cx.debug_bounds("mission-more").is_some()
    });
    click(cx, "mission-more");
    until(cx, "mission note", |cx| {
        cx.debug_bounds("menu-label-Note on the mission").is_some()
    });
    click(cx, "menu-label-Note on the mission");
    until(cx, "mission note field", |cx| {
        cx.debug_bounds("flow-note-field").is_some()
    });
    click(cx, "flow-note-field");
    cx.simulate_input("A note");
    cx.run_until_parked();
    assert!(
        !shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    );
    click(cx, "flow-note-save-mission");
    until(cx, "note saved", |cx| {
        shell
            .read_with(cx, |s, cx| s.hub().read(cx).unsaved(cx))
            .is_empty()
    });
    let bad = format!("mission-{}-admission-findings", running.id);
    click(cx, &bad);
    until(cx, "bad mission", |cx| {
        cx.debug_bounds("mission-card-empty").is_some()
    });
    // Start is offered only to a mission that can run; this one says how
    // much it still lacks, listed under its board.
    until(cx, "what it lacks", |cx| {
        cx.debug_bounds("mission-todo").is_some()
    });
    assert!(cx.debug_bounds("prepare-run").is_none());
    click(cx, "mission-todo");
    until(cx, "the to-do under the board", |cx| {
        cx.debug_bounds("canvas-findings").is_some() && cx.debug_bounds("canvas-play-inp").is_some()
    });
    // Its Input's play control still tries, and the node says why not.
    click(cx, "canvas-play-inp");
    until(cx, "start form", |cx| {
        cx.debug_bounds("run-start").is_some()
    });
    click(cx, "run-start");
    until(cx, "required input", |cx| {
        cx.debug_bounds("run-required-topic").is_some()
    });
    click(cx, "run-input-topic");
    cx.simulate_input("A topic");
    let expected = tokio::runtime::Runtime::new().unwrap().block_on(async {
        let client = NodeClient::new(Some(&format!("{}/", running.url))).unwrap();
        let mission = common::call(&client, "mission_show", serde_json::json!({"mission":"admission-findings","full":true})).await.unwrap();
        let error = common::call(&client, "mission_run", json!({"mission":"admission-findings", "input":"inp", "expected_rev":mission["mission"]["rev"], "expected_etag":mission["etag"], "inputs":{"topic":"A topic"}})).await.unwrap_err();
        assert_eq!(error.code, "run_admission_failed");
        let findings: serde_json::Value = serde_json::from_str(error.message.strip_prefix("run admission failed: ").unwrap()).unwrap();
        let title = |id: &str| mission["mission"]["step"].as_array().unwrap().iter().find(|f| f["id"] == id).map_or(id.to_owned(), |f| f["title"].as_str().unwrap().to_owned());
        findings.as_array().unwrap().iter().map(|f| match f["card_id"].as_str().unwrap() { "" => f["message"].as_str().unwrap().to_owned(), id => format!("{}: {}", title(id), f["message"].as_str().unwrap()) }).collect::<Vec<_>>()
    });
    assert!(expected.len() > 1);
    click(cx, "run-start");
    for (i, finding) in expected.iter().enumerate() {
        let selector = format!("run-finding-{i}-{finding}");
        until(cx, "admission finding", |cx| {
            cx.debug_bounds(Box::leak(selector.clone().into_boxed_str()))
                .is_some()
        });
    }
    let _ = std::fs::remove_dir_all(settings.parent().unwrap());
}

fn assert_missing_input_visible(
    cx: &mut VisualTestContext,
    input: &'static str,
    reason: &'static str,
) {
    let field = cx.debug_bounds(input).unwrap();
    let reason = cx.debug_bounds(reason).unwrap();
    let popup = cx.debug_bounds("start-dialog").unwrap();
    let actions = cx.debug_bounds("run-start-actions").unwrap();
    for bounds in [field, reason] {
        assert!(
            bounds.top() >= popup.top() && bounds.bottom() <= actions.top(),
            "missing field and reason must be visible"
        );
    }
    assert!(
        (reason.top() >= field.bottom() && reason.top() - field.bottom() < px(40.))
            || (field.top() >= reason.bottom() && field.top() - reason.bottom() < px(40.)),
        "reason should be next to the field"
    );
}

#[gpui::test]
fn missing_start_inputs_are_visible_and_the_draft_survives(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (release, receiver) = mpsc::channel();
    *RELEASE.lock().unwrap() = Some(receiver);
    let running = start(true);
    let settings = running.value.join("app-settings.json");
    cx.executor().allow_parking();
    cx.update(|cx| {
        ahjo_app_shell::prepare(cx);
        cx.set_app_identity("io.ahjo.test", "Ahjo test");
    });
    let (url, path) = (running.url.clone(), settings.clone());
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_missions_app::build, other],
            Some(url),
            Some(path),
            window,
            cx,
        )
    });
    shell.update(cx, |s, cx| {
        Host::new(s.hub())
            .for_page("test", &[])
            .ask(
                Ask::Reveal {
                    what: "mission".into(),
                    id: "required-journey".into(),
                    node: Some(NodeId(running.id.clone())),
                    part: None,
                    beside: false,
                },
                cx,
            )
            .unwrap();
    });
    until(cx, "mission", |cx| cx.debug_bounds("prepare-run").is_some());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let client = NodeClient::new(Some(&format!("{}/", running.url))).unwrap();
    let runs =
        || runtime.block_on(async { common::call(&client, "run_list", json!({})).await.unwrap() });
    let baseline = runs()["runs"].as_array().unwrap().len();

    for (width, height) in [(1024., 600.), (1280., 800.)] {
        cx.simulate_resize(gpui::size(px(1280.), px(800.)));
        click(cx, "prepare-run");
        until(cx, "start", |cx| cx.debug_bounds("run-start").is_some());
        if cx.debug_bounds("run-start-more").is_some() {
            click(cx, "run-start-more");
        }
        let popup = cx.debug_bounds("start-dialog").unwrap();
        cx.simulate_event(gpui::ScrollEvent {
            position: popup.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-1000.))),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        cx.run_until_parked();
        click(cx, "run-keep-sessions");
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        if width == 1024. {
            let popup = cx.debug_bounds("start-dialog").unwrap();
            cx.simulate_event(gpui::ScrollEvent {
                position: popup.center(),
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-1000.))),
                modifiers: Default::default(),
                touch_phase: gpui::TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            });
            cx.run_until_parked();
            let first = cx.debug_bounds("run-input-zeta").unwrap();
            assert!(
                first.top() < popup.top(),
                "first field must start out of view, field={first:?}, popup={popup:?}"
            );
        }
        click(cx, "run-start");
        until(cx, "first missing reason", |cx| {
            cx.debug_bounds("run-required-zeta").is_some()
        });
        assert_missing_input_visible(cx, "run-input-zeta", "run-required-zeta");
        assert_eq!(runs()["runs"].as_array().unwrap().len(), baseline);
        cx.simulate_input("the first value");
        click(cx, "run-start");
        until(cx, "second missing reason", |cx| {
            cx.debug_bounds("run-required-alpha").is_some()
        });
        assert_missing_input_visible(cx, "run-input-alpha", "run-required-alpha");
        assert_eq!(runs()["runs"].as_array().unwrap().len(), baseline);
        if width == 1024. {
            click(cx, "run-cancel");
        } else {
            cx.simulate_input("the second value");
            click(cx, "run-start");
        }
    }
    until(cx, "one run", |_| {
        runs()["runs"].as_array().unwrap().len() == baseline + 1
    });
    let list = runs();
    let run_id = list["runs"][0]["run_id"].as_str().unwrap();
    let shown = runtime.block_on(async {
        common::call(&client, "run_show", json!({"run": run_id, "events": true}))
            .await
            .unwrap()
    });
    let inputs = shown["state"]["inputs"].as_array().unwrap();
    assert!(
        inputs
            .iter()
            .any(|input| input["name"] == "zeta" && input["value"] == "the first value")
    );
    assert!(
        inputs
            .iter()
            .any(|input| input["name"] == "alpha" && input["value"] == "the second value")
    );
    let ledger = std::fs::read_to_string(
        running
            .value
            .join("missions/runs")
            .join(format!("{run_id}.ndjson")),
    )
    .unwrap();
    let first_event: serde_json::Value =
        serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
    assert_eq!(first_event["data"]["keep_sessions"], true);
    release.send(()).unwrap();
}
