//! Operations against a node with the areas it reads besides its own: the
//! host's timers, through fake `systemctl` and `journalctl` the test writes,
//! and relay runs of command steps, with no seat. The page shows the user's
//! timer with the command it runs, a run that failed, a run that runs and
//! then ends without a Refresh, and a prompt that sends every minute as a
//! band; the system's timers, which cannot be read, are said and leave the
//! rest shown. Linux and macOS only.
#![cfg(unix)]

use std::path::Path;

use ahjo_app_kit::link::client::LinkState;
use ahjo_node_kit::{Built, Listing, Setup};
use ahjo_relay_engine::UnavailableExecutor;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::node::Node;
use ahjo_testkit::sessions;
use ahjo_testkit::tmux::{stubbed_path, write_script};
use gpui::TestAppContext;
use serde_json::{Value, json};

fn relays(setup: &Setup) -> anyhow::Result<Built> {
    ahjo_relays::build_with_executor(setup, Some(Box::new(UnavailableExecutor)))
}
const NO_SEATS: Listing = Listing {
    build: &relays,
    ..ahjo_relays::LISTING
};
const AREAS: &[Listing] = &[
    sessions::LISTING,
    ahjo_scheduled::LISTING,
    ahjo_host::LISTING,
    // Relays resolves Work references through it.
    ahjo_issue::LISTING,
    NO_SEATS,
];

/// The user's fake systemd answers from the files beside it; the system's
/// refuses to list its timers.
const SYSTEMCTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
if [ "$1" != --user ]; then echo 'Failed to connect to bus' >&2; exit 1; fi
shift
case "$1" in
list-timers) cat "$here/user.list" ;;
show) cat "$here/user.show" ;;
*) exit 1 ;;
esac
"#;
const JOURNALCTL: &str = r#"#!/bin/sh
cat "$(dirname "$0")/user.journal"
"#;

/// A relay whose one command step waits for the file its input names,
/// with a limit of `seconds` that fails the run when it runs out.
fn relay(slug: &str, seconds: u32) -> String {
    format!(
        r#"schema = 9
id = "rel_{slug}"
slug = "{slug}"
title = "{slug}"
rev = 1

[[input_card]]
id = "inp_go"
title = "Input"
goal = "Wait for a file."
inputs = [{{ name = "go", description = "The file to wait for", kind = "text", required = true }}]

[[step]]
id = "stp_wait"
title = "Wait"
command = 'while [ ! -e "$go" ]; do sleep 0.1; done'
timeout_seconds = 120
input = [{{ id = "port_in", label = "Input" }}]
output = [{{ id = "port_out", label = "Output" }}]

[[end]]
id = "end_done"
title = "Done"
outcome = "done"

[[limit]]
id = "lim_time"
title = "Limit"
scope = "inp_go"
seconds = {seconds}
when_spent = "fail"

[[wire]]
id = "w_in"
from = "inp_go:out"
to = "stp_wait:port_in"

[[wire]]
id = "w_done"
from = "stp_wait:port_out"
to = "end_done:in"
"#
    )
}

/// The journal's entries for a start of the user's backup.
fn entry(at_ms: u64, id: &str, more: Value) -> String {
    let mut e = json!({
        "__REALTIME_TIMESTAMP": (at_ms * 1000).to_string(),
        "MESSAGE_ID": id,
        "USER_UNIT": "backup.service",
        "USER_INVOCATION_ID": "a",
    });
    e.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    e.to_string()
}

/// The user's backup timer: it ran a minute ago and runs again in a
/// minute, so one of them is in this week whenever the test runs.
fn fake_systemd(dir: &Path) -> std::path::PathBuf {
    let fakes = dir.join("fakes");
    std::fs::create_dir_all(&fakes).unwrap();
    let now = jiff::Timestamp::now().as_millisecond() as u64;
    let (last, next) = (now - 60_000, now + 60_000);
    let config = std::env::var("HOME").unwrap() + "/.config";
    let write = |name: &str, text: String| std::fs::write(fakes.join(name), text).unwrap();
    write(
        "user.list",
        json!([{"next": next * 1000, "last": last * 1000,
                "unit": "backup.timer", "activates": "backup.service"}])
        .to_string(),
    );
    write(
        "user.show",
        format!(
            "Id=backup.timer\nDescription=Nightly backup\nFragmentPath={config}/systemd/user/backup.timer\n\
             TimersMonotonic={{ OnUnitActiveUSec=2min ; next_elapse=0 }}\n\n\
             Id=backup.service\nDescription=Back up\nType=oneshot\n\
             ExecStart={{ path=/usr/local/bin/backup ; argv[]=/usr/local/bin/backup --nightly ; ignore_errors=no ; start_time=[n/a] ; stop_time=[n/a] ; pid=0 ; code=(null) ; status=0/0 }}\n"
        ),
    );
    write(
        "user.journal",
        [
            entry(
                last,
                "7d4958e842da4a758f6c1cdc7b36dcc5",
                json!({"JOB_TYPE": "start"}),
            ),
            entry(
                last + 2000,
                "39f53479d3a045ac8e11786248231fbf",
                json!({"JOB_TYPE": "start", "JOB_RESULT": "done"}),
            ),
        ]
        .join("\n")
            + "\n",
    );
    write_script(&fakes.join("systemctl"), SYSTEMCTL);
    write_script(&fakes.join("journalctl"), JOURNALCTL);
    fakes
}

async fn run(node: &Node, relay: &str, go: &Path) -> String {
    let started = node
        .call(
            "relay_run",
            json!({"relay": relay, "cwd": node.dir(), "inputs": {"go": go}}),
        )
        .await
        .unwrap();
    started["run_id"].as_str().unwrap().to_owned()
}

struct Fixture {
    failed: String,
    running: String,
    /// The file the running run waits for.
    go: std::path::PathBuf,
}

fn start() -> Served<Fixture> {
    serve(move || async move {
        let prompts = ahjo_testkit::fresh_dir("operations-prompts");
        // Paused, so it sends nowhere; it still shows when it would.
        std::fs::write(
            prompts.join("tsk_minutely.json"),
            r#"{"id":"tsk_minutely","name":"Every minute","prompt":"echo hi",
                "targets":[{"sessionName":"alpha"}],
                "schedule":{"type":"interval","everyMinutes":1,"timezone":"UTC"},
                "enabled":true,"paused":true,"createdAt":"2026-06-27T14:00:00Z",
                "updatedAt":"2026-06-27T14:00:00Z"}"#,
        )
        .unwrap();
        let config = format!("[scheduled]\ndir = {prompts:?}\n");
        let node = Node::start(AREAS, &config).await.expect("a node");
        let fakes = fake_systemd(node.dir());
        // SAFETY: set before the node runs any program; this test process
        // runs this test alone.
        unsafe { std::env::set_var("PATH", stubbed_path(&fakes)) };
        for (slug, seconds) in [("late", 1), ("waits", 600)] {
            let applied = node
                .call("relay_apply", json!({"document": relay(slug, seconds)}))
                .await
                .unwrap();
            assert_eq!(applied["validation"]["errors"], json!([]), "{applied}");
        }
        // Waits for a file that never comes, past its one second.
        let failed = run(&node, "late", &node.dir().join("never")).await;
        let waited = node
            .call(
                "run_wait",
                json!({"run": failed, "until": "final", "timeout": 30}),
            )
            .await
            .unwrap();
        assert_eq!(waited["outcome"], "final", "{waited}");
        let shown = node.call("run_show", json!({"run": failed})).await.unwrap();
        assert_eq!(shown["state"]["status"], "failed", "{shown}");
        let go = node.dir().join("go");
        let running = run(&node, "waits", &go).await;
        Started::new(
            node,
            Fixture {
                failed,
                running,
                go,
            },
        )
        .then(move || {
            let _ = std::fs::remove_dir_all(prompts);
        })
    })
}

#[gpui::test]
fn operations_shows_timers_and_runs_beside_prompts_and_a_run_as_it_changes(
    cx: &mut TestAppContext,
) {
    let running = start();
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let settings = ahjo_testkit::fresh_dir("operations-app").join("app.json");
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let url = running.url.clone();
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_scheduled_app::build],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    until(cx, "the link to open", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    until(cx, "the Operations page to show", |cx| {
        shell.read_with(cx, |s, _| s.shown_page()) == Some("scheduled")
    });

    // The prompt every minute is a band, not 10,080 marks.
    until(cx, "the minutely prompt's band", |cx| {
        cx.debug_bounds("band-tsk_minutely").is_some()
    });
    // The failed run, the running one and the user's timer, beside the
    // system's timers that could not be read.
    let failed = leak(format!("occurrence-{}-Failed", running.failed));
    let going = leak(format!("occurrence-{}-Running", running.running));
    until(cx, "both runs on the week", |cx| {
        cx.debug_bounds(failed).is_some() && cx.debug_bounds(going).is_some()
    });
    let timer = |cx: &mut gpui::VisualTestContext| {
        [
            "occurrence-backup.timer-Done",
            "occurrence-backup.timer-Coming",
        ]
        .into_iter()
        .find(|s| cx.debug_bounds(s).is_some())
    };
    until(cx, "the user's timer on the week", |cx| timer(cx).is_some());
    assert!(
        cx.debug_bounds("operations-problem").is_some(),
        "the system's timers, unread, are said"
    );

    // The timer's inspector says what its service runs.
    let shown = timer(cx).unwrap();
    click(cx, shown);
    until(cx, "the timer's command in the inspector", |cx| {
        cx.debug_bounds("timer-command-0").is_some()
    });

    // The running run ends: the page shows it, with no Refresh pressed.
    std::fs::write(&running.go, "").unwrap();
    let done = leak(format!("occurrence-{}-Done", running.running));
    until(cx, "the run's end, with no Refresh", |cx| {
        cx.debug_bounds(done).is_some() && cx.debug_bounds(going).is_none()
    });
}
