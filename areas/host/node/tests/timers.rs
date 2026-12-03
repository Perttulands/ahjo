//! `timer_list` through a testkit node, against fake `systemctl`,
//! `journalctl` and `systemd-analyze` the test writes: no real systemd.
#![cfg(unix)]

use std::path::Path;

use ahjo_host_contract::{HostTimerResult, HostTimerScope, commands::TimersListed};
use ahjo_node_kit::cli;
use ahjo_testkit::{
    node::Node,
    tmux::{stubbed_path, write_script},
};
use serde_json::{Value, json};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
/// systemd's next start of the calendar timer: 2026-12-05 05:30:00 UTC.
const NEXT: u64 = 1_796_448_600_000;
const FROM: u64 = NEXT - 3 * DAY;
/// Holds the calendar's next two days and not its third.
const UNTIL: u64 = NEXT + 2 * DAY + HOUR;

/// Each fake answers from the files beside it, by scope, and notes how it
/// was called.
const SYSTEMCTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
scope=system
if [ "$1" = --user ]; then scope=user; shift; fi
echo "$scope $*" >>"$here/systemctl.calls"
case "$1" in
list-timers) cat "$here/$scope.list" ;;
show) cat "$here/$scope.show" ;;
*) exit 1 ;;
esac
"#;

const JOURNALCTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
scope=system
if [ "$1" = --user ]; then scope=user; shift; fi
echo "$scope $*" >>"$here/journalctl.calls"
if [ "$1" = --system ]; then
  echo 'No journal files were opened due to insufficient permissions.' >&2
  exit 1
fi
cat "$here/user.journal"
"#;

const ANALYZE: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >>"$here/analyze.calls"
for spec; do :; done
[ "$spec" = '*-*-* 05:30:00' ] || { echo "Failed to parse calendar specification '$spec'" >&2; exit 1; }
cat "$here/calendar.out"
"#;

/// The journal's entries for an invocation of a user unit.
fn entry(at: u64, id: &str, unit: &str, invocation: &str, more: Value) -> String {
    let mut e = json!({
        "__REALTIME_TIMESTAMP": (at * 1000).to_string(),
        "MESSAGE_ID": id,
        "USER_UNIT": unit,
        "USER_INVOCATION_ID": invocation,
    });
    e.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    e.to_string()
}

fn write(fakes: &Path, name: &str, text: impl AsRef<str>) {
    std::fs::write(fakes.join(name), text.as_ref()).unwrap();
}

fn fakes(dir: &Path) -> std::path::PathBuf {
    let fakes = dir.join("fakes");
    std::fs::create_dir_all(&fakes).unwrap();
    let config = std::env::var("HOME").unwrap() + "/.config";
    let us = |ms: u64| ms * 1000;
    // The user's: a calendar backup and a monotonic squire of the user's
    // own, and the distribution's launchpadlib cleaner.
    write(
        &fakes,
        "user.list",
        json!([
            {"next": us(NEXT), "last": us(FROM + 25 * HOUR), "unit": "backup.timer", "activates": "backup.service"},
            {"next": us(FROM + 3 * HOUR), "last": 0, "unit": "squire.timer", "activates": "squire.service"},
            {"next": us(FROM + 5 * HOUR), "last": us(FROM + 2 * HOUR), "unit": "launchpadlib-cache-clean.timer", "activates": "launchpadlib-cache-clean.service"},
        ])
        .to_string(),
    );
    write(
        &fakes,
        "user.show",
        format!(
            "Id=backup.timer\nDescription=Nightly backup\nFragmentPath={config}/systemd/user/backup.timer\n\
             TimersCalendar={{ OnCalendar=*-*-* 05:30:00 ; next_elapse=Sat 2026-12-05 07:30:00 EET }}\n\n\
             Id=backup.service\nDescription=Back up\nType=oneshot\n\
             ExecStart={{ path=/usr/local/bin/backup ; argv[]=/usr/local/bin/backup --nightly ; ignore_errors=no ; start_time=[n/a] ; stop_time=[n/a] ; pid=0 ; code=(null) ; status=0/0 }}\n\n\
             Id=squire.timer\nDescription=The squire every half hour\nFragmentPath={config}/systemd/user/squire.timer\n\
             TimersMonotonic={{ OnUnitActiveUSec=30min ; next_elapse=0 }}\n\n\
             Id=launchpadlib-cache-clean.timer\nDescription=Clean up old files in the Launchpadlib cache\n\
             FragmentPath=/usr/lib/systemd/user/launchpadlib-cache-clean.timer\n\
             TimersMonotonic={{ OnUnitActiveUSec=1d ; next_elapse=0 }}\n"
        ),
    );
    // The system's: the host's own landmass backup and the distribution's
    // apt-daily.
    write(
        &fakes,
        "system.list",
        json!([
            {"next": us(NEXT), "last": us(FROM + 2 * HOUR), "unit": "landmass-backup.timer", "activates": "landmass-backup.service"},
            {"next": us(NEXT + HOUR), "last": us(FROM + 4 * HOUR), "unit": "apt-daily.timer", "activates": "apt-daily.service"},
        ])
        .to_string(),
    );
    write(
        &fakes,
        "system.show",
        "Id=landmass-backup.timer\nDescription=Nightly landmass backup\n\
         FragmentPath=/etc/systemd/system/landmass-backup.timer\n\
         TimersCalendar={ OnCalendar=*-*-* 05:30:00 ; next_elapse=Sat 2026-12-05 07:30:00 EET }\n\n\
         Id=apt-daily.timer\nDescription=Daily apt download activities\n\
         FragmentPath=/usr/lib/systemd/system/apt-daily.timer\n\
         TimersCalendar={ OnCalendar=*-*-* 06,18:00:00 ; next_elapse=Sat 2026-12-05 08:00:00 EET }\n",
    );
    let (done, failed) = (FROM + HOUR, FROM + 25 * HOUR);
    let journal = [
        // Began before the window: its start is not read.
        entry(
            FROM + 60_000,
            "ae8f7b866b0347b9af31fe1c80b127c0",
            "backup.service",
            "early",
            json!({}),
        ),
        entry(
            done,
            "7d4958e842da4a758f6c1cdc7b36dcc5",
            "backup.service",
            "a",
            json!({"JOB_TYPE": "start"}),
        ),
        // A oneshot's `Finished` is its end; a short one logs no
        // `Consumed` after it.
        entry(
            done + 9000,
            "39f53479d3a045ac8e11786248231fbf",
            "backup.service",
            "a",
            json!({"JOB_TYPE": "start", "JOB_RESULT": "done"}),
        ),
        entry(
            failed,
            "7d4958e842da4a758f6c1cdc7b36dcc5",
            "backup.service",
            "b",
            json!({"JOB_TYPE": "start"}),
        ),
        entry(
            failed + 6000,
            "98e322203f7a4ed290d09fe03c09fe15",
            "backup.service",
            "b",
            json!({"EXIT_CODE": "exited", "EXIT_STATUS": "1"}),
        ),
        entry(
            failed + 6200,
            "d9b373ed55a64feb8242e02dbe79a49c",
            "backup.service",
            "b",
            json!({"UNIT_RESULT": "exit-code"}),
        ),
        entry(
            failed + 6200,
            "be02cf6855d2428ba40df7e9d022f03d",
            "backup.service",
            "b",
            json!({"JOB_TYPE": "start", "JOB_RESULT": "failed"}),
        ),
        entry(
            failed + 6200,
            "ae8f7b866b0347b9af31fe1c80b127c0",
            "backup.service",
            "b",
            json!({}),
        ),
    ];
    write(&fakes, "user.journal", journal.join("\n") + "\n");
    // As systemd-analyze says it on a host in Helsinki: each time in UTC
    // on the line after it.
    write(
        &fakes,
        "calendar.out",
        "Normalized form: *-*-* 05:30:00\n\
         \x20   Next elapse: Sat 2026-12-05 07:30:00 EET\n\
         \x20      (in UTC): Sat 2026-12-05 05:30:00 UTC\n\
         \x20      From now: 2 days left\n\
         \x20  Iteration #2: Sun 2026-12-06 07:30:00 EET\n\
         \x20      (in UTC): Sun 2026-12-06 05:30:00 UTC\n\
         \x20      From now: 3 days left\n\
         \x20  Iteration #3: Mon 2026-12-07 07:30:00 EET\n\
         \x20      (in UTC): Mon 2026-12-07 05:30:00 UTC\n\
         \x20      From now: 4 days left\n\
         \x20  Iteration #4: Tue 2026-12-08 07:30:00 EET\n\
         \x20      (in UTC): Tue 2026-12-08 05:30:00 UTC\n\
         \x20      From now: 5 days left\n",
    );
    write_script(&fakes.join("systemctl"), SYSTEMCTL);
    write_script(&fakes.join("journalctl"), JOURNALCTL);
    write_script(&fakes.join("systemd-analyze"), ANALYZE);
    fakes
}

#[tokio::test(flavor = "multi_thread")]
async fn timers_are_the_hosts_own_with_what_the_journal_and_calendar_say() {
    let node = Node::start(&[ahjo_host::LISTING], "").await.unwrap();
    let fakes = fakes(node.dir());
    // SAFETY: set before the node runs any program; nothing else in this
    // test process reads the environment meanwhile.
    unsafe { std::env::set_var("PATH", stubbed_path(&fakes)) };

    let answer = node
        .call("timer_list", json!({"from": FROM, "until": UNTIL}))
        .await
        .unwrap();
    let listed: TimersListed = serde_json::from_value(answer.clone()).unwrap();
    assert_eq!((listed.from, listed.until), (FROM, UNTIL));
    assert_eq!(listed.errors, Vec::<String>::new());
    let units: Vec<&str> = listed.timers.iter().map(|t| t.unit.as_str()).collect();
    assert_eq!(
        units,
        ["backup.timer", "landmass-backup.timer", "squire.timer"],
        "the distribution's timers, user or system, are left out"
    );

    let backup = &listed.timers[0];
    assert_eq!(backup.scope, HostTimerScope::User);
    assert_eq!(backup.service, "backup.service");
    assert_eq!(backup.description, "Nightly backup");
    assert_eq!(backup.triggers, ["OnCalendar=*-*-* 05:30:00"]);
    assert_eq!(
        (backup.next, backup.last),
        (Some(NEXT), Some(FROM + 25 * HOUR))
    );
    assert_eq!(backup.journal_error, None);
    assert!(!backup.capped && !backup.capped_past && !backup.capped_coming);
    assert_eq!(backup.commands, ["/usr/local/bin/backup --nightly"]);
    let seen: Vec<_> = backup
        .activations
        .iter()
        .map(|a| {
            (
                a.start,
                a.end,
                a.result,
                a.exit_status,
                a.failure.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                FROM + HOUR,
                Some(FROM + HOUR + 9000),
                HostTimerResult::Done,
                None,
                None
            ),
            (
                FROM + 25 * HOUR,
                Some(FROM + 25 * HOUR + 6200),
                HostTimerResult::Failed,
                Some(1),
                Some("exit-code")
            ),
            (NEXT, None, HostTimerResult::Coming, None, None),
            (NEXT + DAY, None, HostTimerResult::Coming, None, None),
            (NEXT + 2 * DAY, None, HostTimerResult::Coming, None, None),
        ],
        "past ones from the journal, then systemd's next and the calendar's after it"
    );

    let landmass = &listed.timers[1];
    assert_eq!(landmass.scope, HostTimerScope::System);
    let unread = landmass.journal_error.as_deref().unwrap();
    assert!(
        unread.contains("insufficient permissions"),
        "a journal the node cannot read is said, not shown as no history: {unread}"
    );
    assert!(
        landmass
            .activations
            .iter()
            .all(|a| a.result == HostTimerResult::Coming)
    );
    assert_eq!(landmass.activations.len(), 3);

    let squire = &listed.timers[2];
    assert_eq!(squire.triggers, ["OnUnitActiveSec=30min"]);
    assert_eq!((squire.next, squire.last), (Some(FROM + 3 * HOUR), None));
    let seen: Vec<_> = squire
        .activations
        .iter()
        .map(|a| (a.start, a.result))
        .collect();
    assert_eq!(
        seen,
        [(FROM + 3 * HOUR, HostTimerResult::Coming)],
        "a monotonic timer has only systemd's next"
    );
    assert_eq!(
        squire.journal_error, None,
        "it never ran: nothing is missing"
    );

    // Each manager's journal is asked for its own timers' services only,
    // and the calendar after systemd's next.
    let journal = std::fs::read_to_string(fakes.join("journalctl.calls")).unwrap();
    let user = journal.lines().find(|l| l.starts_with("user ")).unwrap();
    assert!(user.contains("USER_UNIT=backup.service") && user.contains("USER_UNIT=squire.service"));
    assert!(!user.contains("launchpadlib"), "{user}");
    let system = journal.lines().find(|l| l.starts_with("system ")).unwrap();
    assert!(system.contains("UNIT=landmass-backup.service") && !system.contains("apt-daily"));
    let analyze = std::fs::read_to_string(fakes.join("analyze.calls")).unwrap();
    assert!(
        analyze
            .lines()
            .all(|l| l.contains(&format!("--base-time=@{}", NEXT / 1000))),
        "{analyze}"
    );

    // The command line gives the same answer.
    let args = [
        "list",
        "--from",
        &FROM.to_string(),
        "--until",
        &UNTIL.to_string(),
        "--node",
        &node.url(),
        "--json",
    ]
    .map(String::from);
    let mut out = Vec::new();
    assert_eq!(cli::run("timer", &args, &mut out).await.unwrap(), 0);
    assert_eq!(answer, serde_json::from_slice::<Value>(&out).unwrap());

    // Without a window: a day back and a week ahead. A window that ends
    // before it starts is refused.
    let default = node.call("timer_list", json!({})).await.unwrap();
    let span = default["until"].as_u64().unwrap() - default["from"].as_u64().unwrap();
    assert_eq!(span, 8 * DAY);
    let refused = node
        .call("timer_list", json!({"from": UNTIL, "until": FROM}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ahjo_host_contract::BAD_REQUEST);
}
