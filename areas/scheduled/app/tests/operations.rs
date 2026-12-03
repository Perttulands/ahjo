//! Operations against a node with the area it reads besides its own: the
//! host's timers, through fake `systemctl` and `journalctl` the test writes.
//! The page shows the user's timer with the command it runs and a prompt
//! that sends every minute as a band; the system's timers, which cannot be
//! read, are said and leave the rest shown. Linux and macOS only.
#![cfg(unix)]

use std::path::Path;

use ahjo_app_kit::link::client::LinkState;
use ahjo_node_kit::Listing;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::node::Node;
use ahjo_testkit::sessions;
use ahjo_testkit::tmux::{stubbed_path, write_script};
use gpui::TestAppContext;
use serde_json::{Value, json};

const AREAS: &[Listing] = &[
    sessions::LISTING,
    ahjo_scheduled::LISTING,
    ahjo_host::LISTING,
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

fn start() -> Served<()> {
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
        Started::new(node, ()).then(move || {
            let _ = std::fs::remove_dir_all(prompts);
        })
    })
}

#[gpui::test]
fn operations_shows_timers_beside_prompts(cx: &mut TestAppContext) {
    let running = start();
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
    // The user's timer, beside the system's timers that could not be read.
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
}
