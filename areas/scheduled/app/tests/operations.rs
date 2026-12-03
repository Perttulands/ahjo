//! Operations against a node with the area it reads besides its own: the
//! host's timers, through fake `systemctl` and `journalctl` the test writes.
//! The page shows the user's timer with the command it runs and a prompt
//! that sends every minute as a band; the system's timers, which cannot be
//! read, are said and leave the rest shown. A timer that has started is
//! read again once, only while the window is active, and a node out of
//! reach shows nothing as current. Linux and macOS only.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use ahjo_app_kit::link::client::LinkState;
use ahjo_app_shell::Shell;
use ahjo_node_kit::Listing;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::node::Node;
use ahjo_testkit::sessions;
use ahjo_testkit::tmux::{stubbed_path, write_script};
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const AREAS: &[Listing] = &[
    sessions::LISTING,
    ahjo_scheduled::LISTING,
    ahjo_host::LISTING,
];

/// How often the page moves now while it is shown in the active window.
const TICK: Duration = Duration::from_secs(30);

/// The user's fake systemd answers from the files beside it; the system's
/// refuses to list its timers. Each list of the user's timers is counted
/// in `calls`; each answers `user.list`, or, while `overdue` is there, with
/// a start two minutes gone that is later on each call (one listed in the
/// same second as the last is still a new one), and waits while `hold` is
/// there.
const SYSTEMCTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
if [ "$1" != --user ]; then echo 'Failed to connect to bus' >&2; exit 1; fi
shift
case "$1" in
list-timers)
  echo >> "$here/calls"
  i=0
  while [ -e "$here/hold" ] && [ $i -lt 200 ]; do sleep 0.1; i=$((i+1)); done
  if [ -e "$here/overdue" ]; then
    now=$(date +%s)
    printf '[{"next":%s000000,"last":%s000000,"unit":"backup.timer","activates":"backup.service"}]' \
      $((now - 120 + $(wc -l < "$here/calls"))) $((now - 86400))
  else cat "$here/user.list"
  fi ;;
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

fn now_ms() -> u64 {
    jiff::Timestamp::now().as_millisecond() as u64
}

/// systemd's list of the user's backup timer, times in Unix ms.
fn listed(next: u64, last: u64) -> String {
    json!([{"next": next * 1000, "last": last * 1000,
            "unit": "backup.timer", "activates": "backup.service"}])
    .to_string()
}

/// The user's backup timer: it ran a minute ago and runs again in a
/// minute, so one of them is in this week whenever the test runs.
fn fake_systemd(dir: &Path) -> PathBuf {
    let fakes = dir.join("fakes");
    std::fs::create_dir_all(&fakes).unwrap();
    let now = now_ms();
    let (last, next) = (now - 60_000, now + 60_000);
    let config = std::env::var("HOME").unwrap() + "/.config";
    let write = |name: &str, text: String| std::fs::write(fakes.join(name), text).unwrap();
    write("user.list", listed(next, last));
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

/// A node with a paused prompt every minute and the user's fake systemd,
/// whose folder is the value.
fn start() -> Served<PathBuf> {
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
        Started::new(node, fakes.clone()).then(move || {
            let _ = std::fs::remove_dir_all(prompts);
        })
    })
}

/// The app on Operations against `url`, its link open. An `active` window
/// is brought forward first, as the user's is.
fn open<'a>(
    cx: &'a mut TestAppContext,
    url: &str,
    active: bool,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let settings = ahjo_testkit::fresh_dir("operations-app").join("app.json");
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let url = url.to_string();
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_scheduled_app::build],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    if active {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(cx.update(|window, _| window.is_window_active()));
    }
    until(cx, "the link to open", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    until(cx, "the Operations page to show", |cx| {
        shell.read_with(cx, |s, _| s.shown_page()) == Some("scheduled")
    });
    (shell, cx)
}

/// How many times the node listed the user's timers.
fn calls(fakes: &Path) -> usize {
    std::fs::read_to_string(fakes.join("calls"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

/// Lets what was asked come back: the node answers on threads of its own.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..10 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(50));
    }
    cx.run_until_parked();
}

/// Now moves on by one tick of the page's clock.
fn tick(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(TICK);
    cx.run_until_parked();
}

/// The user's backup timer on the week, as done or coming.
fn timer_shown(cx: &mut VisualTestContext) -> Option<&'static str> {
    [
        "occurrence-backup.timer-Done",
        "occurrence-backup.timer-Coming",
    ]
    .into_iter()
    .find(|s| cx.debug_bounds(s).is_some())
}

#[gpui::test]
fn operations_shows_timers_beside_prompts(cx: &mut TestAppContext) {
    let running = start();
    let (_shell, cx) = open(cx, &running.url, false);

    // The prompt every minute is a band, not 10,080 marks.
    until(cx, "the minutely prompt's band", |cx| {
        cx.debug_bounds("band-tsk_minutely").is_some()
    });
    // The user's timer, beside the system's timers that could not be read.
    until(cx, "the user's timer on the week", |cx| {
        timer_shown(cx).is_some()
    });
    assert!(
        cx.debug_bounds("operations-problem").is_some(),
        "the system's timers, unread, are said"
    );

    // The timer's inspector says what its service runs.
    let shown = timer_shown(cx).unwrap();
    click(cx, shown);
    until(cx, "the timer's command in the inspector", |cx| {
        cx.debug_bounds("timer-command-0").is_some()
    });
}

/// The timer's start two minutes ago was listed as coming; read again, it
/// has run and the next is an hour on. The page reads it again on its own,
/// once, and after that gathers its operations as now moves, not as it
/// paints.
#[gpui::test]
fn a_timer_that_has_started_is_read_again_once_without_refresh(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.value.clone();
    let now = now_ms();
    let list = fakes.join("user.list");
    std::fs::write(&list, listed(now - 120_000, now - 86_400_000)).unwrap();
    let (_shell, cx) = open(cx, &running.url, true);
    until(cx, "the user's timer on the week", |cx| {
        timer_shown(cx).is_some()
    });
    settle(cx);
    let read = calls(&fakes);
    std::fs::write(&list, listed(now + 3_600_000, now - 60_000)).unwrap();

    tick(cx);
    until(cx, "the started timer read again", |_| {
        calls(&fakes) == read + 1
    });
    settle(cx);

    // Painting gathers nothing; now moving gathers once.
    let gathered = ahjo_scheduled_app::ops::gathered();
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    assert_eq!(
        ahjo_scheduled_app::ops::gathered(),
        gathered,
        "a paint gathers nothing"
    );
    tick(cx);
    assert_eq!(
        ahjo_scheduled_app::ops::gathered(),
        gathered + 1,
        "now moving gathers once"
    );

    for _ in 0..3 {
        tick(cx);
        settle(cx);
    }
    assert_eq!(calls(&fakes), read + 1, "its next is coming: no more reads");
}

/// A start systemd still lists as passed after the page read again for it
/// is not read for on every tick after.
#[gpui::test]
fn a_start_still_listed_as_passed_is_read_for_once(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.value.clone();
    let now = now_ms();
    std::fs::write(
        fakes.join("user.list"),
        listed(now - 120_000, now - 86_400_000),
    )
    .unwrap();
    let (_shell, cx) = open(cx, &running.url, true);
    until(cx, "the timers read", |_| calls(&fakes) >= 1);
    settle(cx);
    let read = calls(&fakes);
    tick(cx);
    until(cx, "the passed start read for", |_| {
        calls(&fakes) == read + 1
    });
    for _ in 0..4 {
        tick(cx);
        settle(cx);
    }
    assert_eq!(calls(&fakes), read + 1, "read for once, not on every tick");
}

/// A timer always overdue is read on every tick while the window is
/// active; with the window back, nothing ticks and nothing is read, and
/// coming forward reads at once.
#[gpui::test]
fn nothing_is_read_or_gathered_while_the_window_is_back(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.value.clone();
    std::fs::write(fakes.join("overdue"), "").unwrap();
    let (_shell, cx) = open(cx, &running.url, true);
    until(cx, "the timers read", |_| calls(&fakes) >= 1);
    settle(cx);
    let before = calls(&fakes);
    tick(cx);
    until(cx, "the overdue timer read again", |_| {
        calls(&fakes) == before + 1
    });
    settle(cx);

    cx.deactivate_window();
    assert!(!cx.update(|window, _| window.is_window_active()));
    let (read, gathered) = (calls(&fakes), ahjo_scheduled_app::ops::gathered());
    for _ in 0..4 {
        tick(cx);
        settle(cx);
    }
    assert_eq!(calls(&fakes), read, "no read while the window is back");
    assert_eq!(
        ahjo_scheduled_app::ops::gathered(),
        gathered,
        "no tick while the window is back"
    );

    cx.update(|window, _| window.activate_window());
    until(cx, "coming forward reads the overdue timer", |_| {
        calls(&fakes) == read + 1
    });
}

/// The node goes out of reach while a read of its prompts and one of its
/// timers are on their way: its prompts and timers leave the week, and
/// the answers that come after do not put them back.
#[gpui::test]
fn a_node_out_of_reach_shows_neither_its_prompts_nor_its_timers(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.value.clone();
    let (shell, cx) = open(cx, &running.url, true);
    until(cx, "the band and the timer", |cx| {
        cx.debug_bounds("band-tsk_minutely").is_some() && timer_shown(cx).is_some()
    });
    settle(cx);
    // The timer in the inspector, which stays open beside the week.
    let shown = timer_shown(cx).unwrap();
    click(cx, shown);
    until(cx, "the timer's command in the inspector", |cx| {
        cx.debug_bounds("timer-command-0").is_some()
    });

    // Today reads both again; the timers' read waits in systemctl.
    let read = calls(&fakes);
    std::fs::write(fakes.join("hold"), "").unwrap();
    click(cx, "operations-today");
    until(cx, "the timers' read on its way", |_| {
        calls(&fakes) == read + 1
    });
    let stopping = std::thread::spawn(move || drop(running));
    until(cx, "the link to leave Open", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state != LinkState::Open
        })
    });
    // The node, stopping, may already have removed its folder.
    let _ = std::fs::remove_file(fakes.join("hold"));
    stopping.join().unwrap();
    settle(cx);

    assert!(
        cx.debug_bounds("band-tsk_minutely").is_none(),
        "the prompt left"
    );
    assert!(timer_shown(cx).is_none(), "the timer left");
    assert!(
        cx.debug_bounds("timer-command-0").is_none(),
        "the inspector no longer shows the timer as current"
    );
    assert!(
        cx.debug_bounds("operations-problem").is_none(),
        "no answer that came late is shown"
    );
}
