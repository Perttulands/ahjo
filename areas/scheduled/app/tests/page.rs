//! The Scheduled page opens in the app against a real node (terminals and
//! scheduled over a scratch tmux, started through the testkit) and lists a
//! prompt made through the CLI and a prompt migrated from disk. It offers the
//! sessions the Sessions page publishes. Linux and macOS only; skips without tmux
//! unless `AHJO_REQUIRE_TMUX=1`.
#![cfg(unix)]

use ahjo_testkit::app::{Served, Started, serve, until};

use ahjo_app_kit::Host;
use ahjo_app_kit::link::client::LinkState;
use ahjo_node_kit::{Listing, cli};
use ahjo_terminals_contract::{Session, SessionList};
use ahjo_testkit::node::Node;
use ahjo_testkit::tmux::{Server, eventually, session_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;

const AREAS: &[Listing] = &[ahjo_terminals::LISTING, ahjo_scheduled::LISTING];

/// A running node, on its own thread and runtime.
struct Fixture {
    /// The prompt the CLI scheduled.
    prompt: String,
}

/// A node with a session `alpha` and one prompt made through the CLI.
fn start() -> Option<Served<Fixture>> {
    let tmux = Server::start_in("scheduled-page")?;
    Some(serve(move || async move {
        tmux.new_session("alpha", 100, 30);
        tmux.new_session("beta", 100, 30);
        let prompts = tmux.dir().join("scheduled-prompts");
        std::fs::create_dir(&prompts).unwrap();
        std::fs::write(
            prompts.join("tsk_existing.json"),
            r#"{"id":"tsk_existing","name":"Existing prompt","prompt":"echo old",
                "targets":[{"sessionName":"alpha"}],
                "schedule":{"type":"interval","everyMinutes":10,"timezone":"UTC"},
                "enabled":true,"paused":true,"createdAt":"2026-06-27T14:00:00Z",
                "updatedAt":"2026-06-27T14:00:00Z"}"#,
        )
        .unwrap();
        let config = format!(
            "[terminals]\nsocket = {:?}\n[scheduled]\ndir = {prompts:?}\n",
            tmux.socket_path()
        );
        let node = Node::start(AREAS, &config).await.expect("a node");
        let sessions = node.sessions();
        eventually("alpha's pane read", || {
            session_text(sessions.as_ref(), "alpha")?
                .contains('$')
                .then_some(())
        })
        .await;
        let args: Vec<String> = [
            "create",
            "--name",
            "nudge",
            "--prompt",
            "echo hi",
            "--sessions",
            "alpha",
            "--every",
            "60",
            "--node",
            &node.url(),
        ]
        .map(String::from)
        .to_vec();
        let code = cli::run("scheduled", &args, &mut Vec::new())
            .await
            .expect("the CLI ran");
        assert_eq!(code, 0, "the CLI made the prompt");
        let listed = node.call("scheduled_list", json!({})).await.expect("list");
        let id = listed["scheduled_prompts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|prompt| prompt["name"] == "nudge")
            .expect("the CLI scheduled a prompt")["id"]
            .as_str()
            .expect("its id")
            .to_owned();
        Started::new(node, Fixture { prompt: id }).then(move || drop(tmux))
    }))
}

fn cli_call(url: &str, args: &[&str]) -> serde_json::Value {
    let mut args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    args.extend(["--node".into(), url.into(), "--json".into()]);
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async move {
                let mut output = Vec::new();
                assert_eq!(cli::run("scheduled", &args, &mut output).await.unwrap(), 0);
                serde_json::from_slice(&output).unwrap()
            })
    })
    .join()
    .unwrap()
}

#[gpui::test]
fn the_page_lists_a_prompt_made_through_the_cli(cx: &mut TestAppContext) {
    let Some(running) = start() else {
        assert!(
            std::env::var_os("AHJO_REQUIRE_TMUX").is_none(),
            "AHJO_REQUIRE_TMUX is set but tmux did not start"
        );
        return;
    };
    let (node, prompt) = (&running.id, &running.prompt);
    let selector = format!("prompt-{node}-{prompt}");
    let settings = std::env::temp_dir()
        .join(format!("ahjo-scheduled-page-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().expect("its folder")).expect("a folder");
    // The node and the link run on their own threads.
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let (url, path) = (running.url.clone(), settings.clone());
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_scheduled_app::build],
            Some(url),
            Some(path),
            window,
            cx,
        )
    });
    until(cx, "the link to open", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    until(cx, "the Scheduled page to show", |cx| {
        shell.read_with(cx, |s, _| s.shown_page()) == Some("scheduled")
    });
    until(cx, "the prompt to be listed", |cx| {
        cx.debug_bounds(Box::leak(selector.clone().into_boxed_str()))
            .is_some()
    });

    let existing: &'static str = Box::leak(format!("prompt-{node}-tsk_existing").into_boxed_str());
    until(cx, "the migrated prompt to be listed", |cx| {
        cx.debug_bounds(existing).is_some()
    });

    // Its row selects the prompt, and the detail names it.
    let at = cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("its card")
        .center();
    cx.simulate_click(at, Modifiers::none());
    until(cx, "the detail to open", |cx| {
        cx.debug_bounds("prompt-send").is_some()
    });

    let pause = cx.debug_bounds("prompt-pause-false").unwrap().center();
    cx.simulate_click(pause, Modifiers::none());
    until(cx, "paused notice", |cx| {
        cx.debug_bounds("scheduled-banner-Prompt paused.").is_some()
            && cx.debug_bounds("prompt-pause-true").is_some()
    });
    cli_call(&running.url, &["resume", prompt]);
    until(cx, "CLI resume on the open page", |cx| {
        cx.debug_bounds("prompt-pause-false").is_some()
            && cx.debug_bounds("scheduled-banner-Prompt paused.").is_none()
    });
    cli_call(
        &running.url,
        &["edit", prompt, "--name", "CLI edited prompt"],
    );
    until(cx, "CLI edit on the open page", |cx| {
        cx.debug_bounds("scheduled-prompt-name-CLI edited prompt")
            .is_some()
    });
    let copied = cli_call(&running.url, &["copy", prompt]);
    let copy = format!(
        "prompt-{node}-{}",
        copied["scheduled_prompt"]["id"].as_str().unwrap()
    );
    until(cx, "CLI copy on the open page", |cx| {
        cx.debug_bounds(Box::leak(copy.clone().into_boxed_str()))
            .is_some()
    });

    // Publish the two scratch tmux sessions as the Sessions page does.
    shell.update(cx, |s, cx| {
        let list = SessionList {
            sessions: ["alpha", "beta"]
                .into_iter()
                .map(|name| Session {
                    node: node.to_string(),
                    name: name.into(),
                    ..Session::default()
                })
                .collect(),
            ..Default::default()
        };
        let terminals = Host::new(s.hub()).for_page("sessions", &[]);
        terminals.publish(list, cx).expect("one publisher");
    });
    let new_button = cx.debug_bounds("scheduled-new").unwrap().center();
    cx.simulate_click(new_button, Modifiers::none());
    let alpha: &'static str = Box::leak(format!("pick-{node}-:alpha").into_boxed_str());
    let beta: &'static str = Box::leak(format!("pick-{node}-:beta").into_boxed_str());
    until(cx, "both sessions offered in the form", |cx| {
        cx.debug_bounds(alpha).is_some() && cx.debug_bounds(beta).is_some()
    });
    let at = cx.debug_bounds(alpha).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    until(cx, "alpha selected", |cx| {
        cx.debug_bounds("chosen-:alpha").is_some()
    });
    let at = cx.debug_bounds(beta).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    until(cx, "beta selected", |cx| {
        cx.debug_bounds("chosen-:beta").is_some() && cx.debug_bounds("chosen-:alpha").is_some()
    });
    // A second press lets a session go again.
    cx.simulate_click(at, Modifiers::none());
    until(cx, "beta let go", |cx| {
        cx.debug_bounds("chosen-:beta").is_none()
    });
    cx.simulate_click(at, Modifiers::none());
    until(cx, "beta chosen again", |cx| {
        cx.debug_bounds("chosen-:beta").is_some()
    });
    let prompt_field = cx.debug_bounds("scheduled-prompt").unwrap().center();
    cx.simulate_click(prompt_field, Modifiers::none());
    cx.simulate_input("echo journey-42");
    let every = cx.debug_bounds("mode-Every").unwrap().center();
    cx.simulate_click(every, Modifiers::none());
    let save = cx.debug_bounds("form-save").unwrap().center();
    cx.simulate_click(save, Modifiers::none());
    until(cx, "the created prompt notice", |cx| {
        cx.debug_bounds("scheduled-banner-Prompt scheduled.")
            .is_some()
    });
    let url = running.url.clone();
    let saved = std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let args = ["list", "--node", &url, "--json"].map(String::from);
            let mut output = Vec::new();
            assert_eq!(cli::run("scheduled", &args, &mut output).await.unwrap(), 0);
            let list: serde_json::Value = serde_json::from_slice(&output).unwrap();
            let prompt = list["scheduled_prompts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|prompt| prompt["name"] == "echo journey-42")
                .expect("created prompt");
            let id = prompt["id"].as_str().unwrap();
            let args = ["show", id, "--node", &url, "--json"].map(String::from);
            let mut output = Vec::new();
            assert_eq!(cli::run("scheduled", &args, &mut output).await.unwrap(), 0);
            serde_json::from_slice::<serde_json::Value>(&output).unwrap()
        })
    })
    .join()
    .unwrap();
    let created = &saved["scheduled_prompt"];
    assert_eq!(created["prompt"], "echo journey-42");
    assert_eq!(created["schedule"]["type"], "interval");
    let targets = created["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2);
    assert!(targets.iter().any(|t| t["session_name"] == "alpha"));
    assert!(targets.iter().any(|t| t["session_name"] == "beta"));
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let at = cx.debug_bounds(id).expect(id).center();
        cx.simulate_click(at, Modifiers::none());
    };
    click(cx, "prompt-send");
    until(cx, "send delivery shown", |cx| {
        cx.debug_bounds("scheduled-banner-Sent to 2 sessions.")
            .is_some()
    });
    click(cx, "prompt-pause-false");
    until(cx, "paused", |cx| {
        cx.debug_bounds("prompt-pause-true").is_some()
    });
    click(cx, "prompt-pause-true");
    until(cx, "resumed", |cx| {
        cx.debug_bounds("prompt-pause-false").is_some()
    });
    click(cx, "prompt-edit");
    until(cx, "edit form", |cx| {
        cx.debug_bounds("scheduled-prompt").is_some()
    });
    click(cx, "scheduled-prompt");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("echo edited-42");
    click(cx, "form-save");
    until(cx, "updated prompt", |cx| {
        cx.debug_bounds("scheduled-banner-Prompt updated.")
            .is_some()
    });
    // Duplicate and Delete wait in the head's "…" menu.
    click(cx, "prompt-more");
    until(cx, "the prompt's menu", |cx| {
        cx.debug_bounds("menu-row-0").is_some()
    });
    click(cx, "menu-row-0");
    until(cx, "the copy's form", |cx| {
        cx.debug_bounds("mode-Cron").is_some()
    });
    let url = running.url.clone();
    let listed = move || {
        let url = url.clone();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(async move {
                    let args = ["list", "--node", &url, "--json"].map(String::from);
                    let mut output = Vec::new();
                    assert_eq!(cli::run("scheduled", &args, &mut output).await.unwrap(), 0);
                    let listed: serde_json::Value = serde_json::from_slice(&output).unwrap();
                    listed["scheduled_prompts"].as_array().unwrap().clone()
                })
        })
        .join()
        .unwrap()
    };
    assert!(
        !listed()
            .iter()
            .any(|t| t["name"] == "echo journey-42 (copy)"),
        "nothing is saved until the copy's form is"
    );
    click(cx, "mode-Cron");
    until(cx, "cron field", |cx| {
        cx.debug_bounds("scheduled-cron").is_some()
    });
    click(cx, "scheduled-cron");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("0 9 * * 1");
    click(cx, "form-save");
    until(cx, "the copy saved", |cx| {
        cx.debug_bounds("scheduled-banner-Prompt duplicated, paused.")
            .is_some()
    });
    let prompts = listed();
    let named = |name: &str| {
        (prompts.iter())
            .find(|t| t["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name} listed"))
    };
    let cron = named("echo journey-42 (copy)");
    // The copy is the node's scheduled_copy, as the CLI's (form.rs holds
    // that Duplicate saves through it; the node's tests hold that a copy of
    // a disabled prompt stays off).
    assert_eq!(cron["enabled"], named("echo journey-42")["enabled"]);
    assert_eq!(cron["schedule"]["type"], "cron");
    assert_eq!(cron["schedule"]["expression"], "0 9 * * 1");
    assert_eq!(cron["paused"], true, "a copy starts paused");
    assert!(
        cx.debug_bounds("pane-title-echo journey-42 (copy)")
            .is_some(),
        "the copy is the prompt shown"
    );
    click(cx, "prompt-more");
    until(cx, "the prompt's menu", |cx| {
        cx.debug_bounds("menu-row-1").is_some()
    });
    // The first click on Delete only asks; the prompt stays.
    click(cx, "menu-row-1");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("menu-row-1").is_some(),
        "the menu asks again"
    );
    assert!(
        cx.debug_bounds("scheduled-banner-Prompt deleted.")
            .is_none()
    );
    click(cx, "menu-row-1");
    until(cx, "prompt deleted", |cx| {
        cx.debug_bounds("scheduled-banner-Prompt deleted.")
            .is_some()
    });

    // The keyboard alone. N opens a new prompt with the caret already in
    // its prompt: what is typed lands there, so leaving asks first.
    cx.simulate_keystrokes("n");
    until(cx, "the new prompt's form", |cx| {
        cx.debug_bounds("scheduled-prompt").is_some()
    });
    cx.simulate_input("typed without a click");
    cx.simulate_keystrokes("escape");
    until(cx, "Esc asks before discarding what was typed", |cx| {
        cx.debug_bounds(
            "scheduled-banner-This prompt has unsaved changes. Do the same once more to discard them.",
        )
        .is_some()
    });
    cx.simulate_keystrokes("escape");
    until(cx, "Esc again leaves the form", |cx| {
        cx.debug_bounds("scheduled-prompt").is_none()
    });
    // The arrows walk the list: both prompts known here get their turn.
    let copied_id = copied["scheduled_prompt"]["id"].as_str().unwrap();
    let first: &'static str = Box::leak(format!("scheduled-chosen-{prompt}").into_boxed_str());
    let second: &'static str = Box::leak(format!("scheduled-chosen-{copied_id}").into_boxed_str());
    cx.simulate_keystrokes("home");
    let mut turns = vec![];
    for _ in 0..3 {
        cx.run_until_parked();
        turns.push((
            cx.debug_bounds(first).is_some(),
            cx.debug_bounds(second).is_some(),
        ));
        cx.simulate_keystrokes("down");
    }
    assert_eq!(turns.iter().filter(|t| t.0).count(), 1, "{turns:?}");
    assert_eq!(turns.iter().filter(|t| t.1).count(), 1, "{turns:?}");
    assert!(!turns.contains(&(true, true)), "one prompt at a time");
    // Enter edits the chosen prompt.
    cx.simulate_keystrokes("enter");
    until(cx, "Enter opens the chosen prompt's form", |cx| {
        cx.debug_bounds("scheduled-prompt").is_some()
    });
    let _ = std::fs::remove_dir_all(settings.parent().expect("its folder"));
}
