//! Operations against a node with the area it reads besides its own: the
//! host's timers, through fake `systemctl` and `journalctl` the test writes.
//! The page shows the user's timer with the command it runs and a prompt
//! that sends every minute as a band; the system's timers, which cannot be
//! read, are said and leave the rest shown. A timer that has started is
//! read again once, after a short grace and only while the window is
//! active, and a node out of reach shows nothing as current. Linux and
//! macOS only.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ahjo_app_kit::link::client::LinkState;
use ahjo_app_kit::link::socket::Event;
use ahjo_app_shell::Shell;
use ahjo_node_kit::Listing;
use ahjo_scheduled_app::ops::gather_count;
use ahjo_scheduled_app::read_answer_count;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::node::Node;
use ahjo_testkit::sessions::{self, FakeSessions};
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
/// How long after a timer's next start the page reads it again.
const GRACE_MS: u64 = 10_000;

/// The user's fake systemd answers from the files beside it; the system's
/// refuses to list its timers. Each list of the user's timers is counted
/// in `calls` and waits while `hold` is there. It answers `user.list`, or,
/// while `overdue` is there, with a next start two minutes gone that is
/// later on each call (one listed in the same second as the last is still
/// a new one), written to `served` in Unix ms.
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
    next=$((now - 120 + $(wc -l < "$here/calls")))
    echo "${next}000" > "$here/served"
    printf '[{"next":%s000000,"last":%s000000,"unit":"backup.timer","activates":"backup.service"}]' \
      $next $((now - 86400))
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

/// The user's backup timer: it ran as the node started, so its run is in
/// the week the test shows, and runs again in a minute.
fn fake_systemd(dir: &Path) -> PathBuf {
    let fakes = dir.join("fakes");
    std::fs::create_dir_all(&fakes).unwrap();
    let ran = now_ms() - 2000;
    let config = std::env::var("HOME").unwrap() + "/.config";
    let write = |name: &str, text: String| std::fs::write(fakes.join(name), text).unwrap();
    write("user.list", listed(ran + 62_000, ran));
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
                ran,
                "7d4958e842da4a758f6c1cdc7b36dcc5",
                json!({"JOB_TYPE": "start"}),
            ),
            entry(
                ran + 2000,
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

/// What the test reaches on the node: its fake systemd's folder and its
/// sessions.
struct Fixture {
    fakes: PathBuf,
    sessions: Arc<FakeSessions>,
}

/// The whole-hour zone in which now is 12:xx, so the timer's run and next
/// start the tests list around now fall well inside one day on the week,
/// whenever they run. Near midnight its run, drawn at the day's end, is
/// cut to a sliver a click misses (ahjo-fsaz). An `Etc/GMT` name, as the
/// page draws in the system zone's IANA name; its sign is the reverse of
/// the offset.
fn midday_zone() -> String {
    let hour = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .hour();
    match 12 - hour {
        0 => "Etc/GMT".into(),
        east if east > 0 => format!("Etc/GMT-{east}"),
        west => format!("Etc/GMT+{}", -west),
    }
}

/// A node with a paused prompt every minute and the user's fake systemd,
/// with now at midday.
fn start() -> Served<Fixture> {
    // SAFETY: set before anything reads the zone; this test process runs
    // this test alone.
    unsafe { std::env::set_var("TZ", midday_zone()) };
    serve(move || async move {
        let prompts = ahjo_testkit::fresh_dir("operations-prompts");
        // Paused, so it sends nowhere; it still shows when it would. Its
        // target's session is kept by id, so a full list looks the
        // sessions up.
        std::fs::write(
            prompts.join("tsk_minutely.json"),
            r#"{"id":"tsk_minutely","name":"Every minute","prompt":"echo hi",
                "targets":[{"sessionName":"alpha"}],"sessionIds":{"alpha":"$1"},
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
        let sessions = node.fake_sessions();
        Started::new(node, Fixture { fakes, sessions }).then(move || {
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

/// The next start the overdue fake listed last, Unix ms.
fn served(fakes: &Path) -> u64 {
    std::fs::read_to_string(fakes.join("served"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// A selector made at run time, as `debug_bounds` takes them.
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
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

/// The user's timer, once on the week, shown in the inspector.
fn inspect_timer(cx: &mut VisualTestContext) {
    until(cx, "the user's timer on the week", |cx| {
        timer_shown(cx).is_some()
    });
    let shown = timer_shown(cx).unwrap();
    click(cx, shown);
    until(cx, "the timer's command in the inspector", |cx| {
        cx.debug_bounds("timer-command-0").is_some()
    });
}

/// Waits until the page shows the reading whose next start is `next`
/// (Unix ms): the answer has landed and been gathered.
fn shows_next(cx: &mut VisualTestContext, next: u64) {
    let selector = leak(format!("timer-next-{next}"));
    until(cx, &format!("the reading with next {next} shown"), |cx| {
        cx.debug_bounds(selector).is_some()
    });
}

/// A read the test asks for itself (Today), and waits for both its
/// answers: a read the page asked before it has been asked by then.
fn witness(cx: &mut VisualTestContext) {
    let answered = read_answer_count();
    click(cx, "operations-today");
    until(cx, "Today's reads answered", |_| {
        read_answer_count() >= answered + 2
    });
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
    inspect_timer(cx);
}

/// The timer's start 20 s ago was listed as coming; read again, it has run
/// a second ago and the next is an hour on. The page reads it again on its
/// own, once, shows the new reading, and after that gathers its operations
/// as now moves, not as it paints.
#[gpui::test]
fn a_timer_that_has_started_is_read_again_once_without_refresh(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.fakes.clone();
    let now = now_ms();
    let passed = now - 2 * GRACE_MS;
    std::fs::write(fakes.join("user.list"), listed(passed, now - 2000)).unwrap();
    let (_shell, cx) = open(cx, &running.url, true);
    inspect_timer(cx);
    shows_next(cx, passed);
    let read = calls(&fakes);
    let (next, last) = (now + 3_600_000, now - 1000);
    std::fs::write(fakes.join("user.list"), listed(next, last)).unwrap();

    tick(cx);
    shows_next(cx, next);
    assert!(
        cx.debug_bounds(leak(format!("timer-last-{last}")))
            .is_some(),
        "the run a second ago is shown"
    );
    assert_eq!(calls(&fakes), read + 1, "read again once");

    // Painting gathers nothing; now moving gathers once.
    let gathered = gather_count();
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    assert_eq!(gather_count(), gathered, "a paint gathers nothing");
    tick(cx);
    assert_eq!(gather_count(), gathered + 1, "now moving gathers once");

    for _ in 0..3 {
        tick(cx);
    }
    witness(cx);
    assert_eq!(
        calls(&fakes),
        read + 2,
        "its next is coming: only Today read"
    );
}

/// A start that passed less than the grace ago is not read for yet; one
/// further gone is read for once, and not again on later ticks while
/// systemd still lists it as passed.
#[gpui::test]
fn a_passed_start_is_read_for_once_after_the_grace(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.fakes.clone();
    let (_shell, cx) = open(cx, &running.url, true);
    inspect_timer(cx);

    // A second ago: within the grace, so a tick reads nothing.
    let inside = now_ms() - 1000;
    std::fs::write(fakes.join("user.list"), listed(inside, inside - 60_000)).unwrap();
    click(cx, "operations-today");
    shows_next(cx, inside);
    let read = calls(&fakes);
    tick(cx);
    witness(cx);
    assert_eq!(calls(&fakes), read + 1, "within the grace: only Today read");

    // Twice the grace ago, and still listed so after it is read for.
    let past = now_ms() - 2 * GRACE_MS;
    std::fs::write(fakes.join("user.list"), listed(past, past - 60_000)).unwrap();
    click(cx, "operations-today");
    shows_next(cx, past);
    let read = calls(&fakes);
    tick(cx);
    until(cx, "the passed start read for", |_| {
        calls(&fakes) == read + 1
    });
    for _ in 0..4 {
        tick(cx);
    }
    witness(cx);
    assert_eq!(calls(&fakes), read + 2, "read for once, then only Today");
}

/// A timer always overdue is read on every tick while the window is
/// active; with the window back, nothing ticks and nothing is read, and
/// coming forward reads at once.
#[gpui::test]
fn nothing_is_read_or_gathered_while_the_window_is_back(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.fakes.clone();
    std::fs::write(fakes.join("overdue"), "").unwrap();
    let (_shell, cx) = open(cx, &running.url, true);
    inspect_timer(cx);
    shows_next(cx, served(&fakes));
    let (before, answered) = (calls(&fakes), read_answer_count());
    tick(cx);
    // Answered, not only asked: a late answer would count towards the
    // witness's below while Today's read of the timers is still on its way,
    // and a node still reading is not read again on coming forward.
    until(cx, "the overdue timer read again and answered", |_| {
        calls(&fakes) == before + 1 && read_answer_count() > answered
    });
    shows_next(cx, served(&fakes));

    cx.deactivate_window();
    assert!(!cx.update(|window, _| window.is_window_active()));
    let (read, gathered) = (calls(&fakes), gather_count());
    for _ in 0..4 {
        tick(cx);
    }
    assert_eq!(gather_count(), gathered, "no tick while the window is back");
    witness(cx);
    assert_eq!(
        calls(&fakes),
        read + 1,
        "no read while the window is back: only Today's"
    );

    cx.update(|window, _| window.activate_window());
    until(cx, "coming forward reads the overdue timer", |_| {
        calls(&fakes) == read + 2
    });
}

/// One start of the user's backup, `Starting` then `Finished` or a
/// failure, as invocation `invocation`.
fn backup_start(at_ms: u64, invocation: &str, failed: bool) -> [String; 2] {
    let started = entry(
        at_ms,
        "7d4958e842da4a758f6c1cdc7b36dcc5",
        json!({"JOB_TYPE": "start", "USER_INVOCATION_ID": invocation}),
    );
    let ended = if failed {
        entry(
            at_ms + 2000,
            "d9b373ed55a64feb8242e02dbe79a49c",
            json!({"UNIT_RESULT": "exit-code", "USER_INVOCATION_ID": invocation}),
        )
    } else {
        entry(
            at_ms + 2000,
            "39f53479d3a045ac8e11786248231fbf",
            json!({"JOB_TYPE": "start", "JOB_RESULT": "done", "USER_INVOCATION_ID": invocation}),
        )
    };
    [started, ended]
}

/// Last week, the backup started 20 times on Tuesday, two of them failing,
/// and twice on Wednesday. The node says Tuesday is frequent: the page
/// draws it as one band with its counts and marks its failures, Wednesday
/// as a mark for each start, and the inspector gives Tuesday's counts.
#[gpui::test]
fn a_frequent_day_is_a_band_with_its_counts_and_a_listed_day_marks(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.fakes.clone();
    let now = now_ms();
    let zone = jiff::tz::TimeZone::system();
    let last_week =
        ahjo_app_kit::widgets::calendar::Days::week_of(jiff::Timestamp::now(), zone).shifted(-1);
    let noon = |day: usize| last_week.start_of(day).as_millisecond() as u64 + 12 * 3_600_000;
    let mut journal = vec![];
    for i in 0..20u64 {
        let failed = i == 3 || i == 7;
        journal.extend(backup_start(
            noon(1) + i * 300_000,
            &format!("t{i}"),
            failed,
        ));
    }
    for i in 0..2u64 {
        journal.extend(backup_start(
            noon(2) + i * 3_600_000,
            &format!("w{i}"),
            false,
        ));
    }
    std::fs::write(fakes.join("user.journal"), journal.join("\n") + "\n").unwrap();
    std::fs::write(
        fakes.join("user.list"),
        listed(now + 3_600_000, noon(2) + 3_600_000),
    )
    .unwrap();
    let (_shell, cx) = open(cx, &running.url, false);
    until(cx, "this week's read shown", |cx| {
        cx.debug_bounds("band-tsk_minutely").is_some()
    });

    click(cx, "operations-back");
    until(cx, "Tuesday's band with its counts", |cx| {
        cx.debug_bounds("band-counts-backup.timer-18-done-2-failed")
            .is_some()
    });
    assert!(
        cx.debug_bounds("occurrence-backup.timer-Failed").is_some(),
        "the frequent day's failures are marked"
    );
    assert!(
        cx.debug_bounds("occurrence-backup.timer-Done").is_some(),
        "the listed day's starts are marked"
    );

    click(cx, "band-backup.timer");
    until(cx, "Tuesday's counts in the inspector", |cx| {
        cx.debug_bounds("timer-day-18-done-2-failed-2-listed")
            .is_some()
    });
}

/// The link to the node leaves Open while a read of its prompts and one of
/// its timers are on their way (the node keeps answering requests): its
/// prompts and timers leave the page at once, and the answers that land
/// after do not put them back.
#[gpui::test]
fn a_node_out_of_reach_shows_neither_its_prompts_nor_its_timers(cx: &mut TestAppContext) {
    let running = start();
    let fakes = running.fakes.clone();
    let (shell, cx) = open(cx, &running.url, true);
    until(cx, "the band", |cx| {
        cx.debug_bounds("band-tsk_minutely").is_some()
    });
    // The timer in the inspector, which stays open beside the week.
    inspect_timer(cx);
    assert!(cx.debug_bounds("operations-count-Prompts-1").is_some());
    assert!(cx.debug_bounds("operations-count-Timers-1").is_some());

    // Today reads both again: the timers' read waits in systemctl, the
    // prompts' as the node looks their sessions up.
    let read = calls(&fakes);
    std::fs::write(fakes.join("hold"), "").unwrap();
    running.sessions.hold();
    click(cx, "operations-today");
    until(cx, "both reads on their way", |_| {
        calls(&fakes) == read + 1 && running.sessions.waiting() == 1
    });

    // The link closes, as when its socket drops.
    let answered = read_answer_count();
    shell.update(cx, |s, cx| {
        s.hub().update(cx, |hub, cx| {
            let link = hub.fleet.here().link_id();
            hub.handle(Event::Closed(link, "the test cut it".into()), cx)
        })
    });
    cx.run_until_parked();
    assert_ne!(
        shell.read_with(cx, |s, cx| s.hub().read(cx).fleet.here().state),
        LinkState::Open
    );
    until(cx, "the node's operations gone", |cx| {
        cx.debug_bounds("operations-count-Prompts-0").is_some()
            && cx.debug_bounds("operations-count-Timers-0").is_some()
    });

    // Both answers land after it.
    std::fs::remove_file(fakes.join("hold")).unwrap();
    running.sessions.release();
    until(cx, "both late answers", |_| {
        read_answer_count() >= answered + 2
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("operations-count-Prompts-0").is_some(),
        "the late prompts' answer is dropped"
    );
    assert!(
        cx.debug_bounds("operations-count-Timers-0").is_some(),
        "the late timers' answer is dropped"
    );
    assert!(
        cx.debug_bounds("timer-command-0").is_none(),
        "the inspector no longer shows the timer as current"
    );
    assert!(cx.debug_bounds("band-tsk_minutely").is_none());
    assert!(timer_shown(cx).is_none());
    assert!(
        cx.debug_bounds("operations-problem").is_none(),
        "no answer that came late is shown"
    );
}
