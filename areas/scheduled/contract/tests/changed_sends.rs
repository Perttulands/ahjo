//! A schedule read with its changed sends, through the schedule's queries
//! at fixed instants: the next send, a window and the days of a week.

use ahjo_scheduled_contract::Schedule;
use ahjo_scheduled_contract::schedule::{
    LISTED_A_DAY, ScheduledSend, SendChange, SendChanges, effective_between, next_effective,
    next_send, sends_between, sends_by_day,
};
use jiff::{SignedDuration, Timestamp};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn cron(expression: &str, timezone: &str) -> Schedule {
    Schedule {
        kind: "cron".into(),
        expression: expression.into(),
        timezone: timezone.into(),
        ..Schedule::default()
    }
}

/// Every day at 09:00 UTC.
fn daily() -> Schedule {
    cron("0 9 * * *", "UTC")
}

fn plus(t: Timestamp, hours: i64) -> Timestamp {
    t.checked_add(SignedDuration::from_hours(hours)).unwrap()
}

/// The seven UTC days from Monday 2026-11-30.
fn week() -> Vec<(Timestamp, Timestamp)> {
    let monday = at("2026-11-30T00:00:00Z");
    (0..7)
        .map(|d| (plus(monday, 24 * d), plus(monday, 24 * (d + 1))))
        .collect()
}

/// Monday 2026-11-30 08:00 UTC, before its 09:00 send.
fn monday_morning() -> Timestamp {
    at("2026-11-30T08:00:00Z")
}

fn changed(s: &Schedule, changes: &[(&str, SendChange)]) -> SendChanges {
    let mut out = SendChanges::default();
    for (nominal, change) in changes {
        out.set(s, at(nominal), *change, monday_morning()).unwrap();
    }
    out
}

fn moved(to: &str) -> SendChange {
    SendChange::MoveTo(at(to))
}

fn send(nominal: &str, effective: &str) -> ScheduledSend {
    ScheduledSend {
        nominal: at(nominal),
        effective: at(effective),
    }
}

fn same(t: &str) -> ScheduledSend {
    ScheduledSend::unchanged(at(t))
}

fn window(s: &Schedule, changes: &SendChanges, from: &str, until: &str) -> Vec<ScheduledSend> {
    let (sends, short) = effective_between(s, changes, None, at(from), at(until), 100);
    assert!(!short);
    sends
}

/// The next send after `after` is the first one a window from just after
/// it holds.
fn next_agrees(s: &Schedule, changes: &SendChanges, after: Timestamp) -> ScheduledSend {
    let next = next_effective(s, changes, after).unwrap();
    let from = after.checked_add(SignedDuration::from_secs(1)).unwrap();
    let (first, _) = effective_between(s, changes, None, from, plus(after, 24 * 40), 1);
    assert_eq!(
        first,
        vec![next],
        "next agrees with the window after {after}"
    );
    next
}

#[test]
fn no_changes_read_the_schedule_as_it_stands() {
    let mut interval = Schedule {
        kind: "interval".into(),
        every_minutes: 90,
        ..Schedule::default()
    };
    let once = Schedule {
        kind: "once".into(),
        timezone: "Europe/Helsinki".into(),
        at: Some(at("2026-12-02T07:00:00Z")),
        ..Schedule::default()
    };
    let none = SendChanges::default();
    for s in [
        daily(),
        cron("* * * * *", "UTC"),
        cron("30 3 * * *", "Europe/Helsinki"),
        cron("*/20 9-10 * * 1-5", "America/New_York"),
        interval.clone(),
        once,
    ] {
        for after in ["2026-10-24T12:00:00Z", "2026-11-30T08:00:00Z"] {
            assert_eq!(
                next_effective(&s, &none, at(after)),
                next_send(&s, at(after)).map(ScheduledSend::unchanged),
                "{s:?} after {after}"
            );
        }
        for first in [None, Some(at("2026-12-01T10:15:00Z"))] {
            let (from, until) = (at("2026-11-30T00:00:00Z"), at("2026-12-07T00:00:00Z"));
            let (plain, plain_short) = sends_between(&s, first, from, until, 50);
            let (sends, short) = effective_between(&s, &none, first, from, until, 50);
            assert_eq!(
                sends,
                plain
                    .into_iter()
                    .map(ScheduledSend::unchanged)
                    .collect::<Vec<_>>()
            );
            assert_eq!(short, plain_short);
        }
    }
    interval.every_minutes = 0;
    assert!(next_effective(&interval, &none, monday_morning()).is_err());
}

#[test]
fn moving_monday_to_thursday_leaves_tuesday_next() {
    let s = daily();
    let changes = changed(
        &s,
        &[("2026-11-30T09:00:00Z", moved("2026-12-03T09:30:00Z"))],
    );
    assert_eq!(
        next_agrees(&s, &changes, monday_morning()),
        same("2026-12-01T09:00:00Z")
    );
    assert_eq!(
        next_agrees(&s, &changes, at("2026-12-03T09:00:00Z")),
        send("2026-11-30T09:00:00Z", "2026-12-03T09:30:00Z")
    );
    // A window of Thursday alone holds Monday's send, moved there.
    assert_eq!(
        window(&s, &changes, "2026-12-03T00:00:00Z", "2026-12-04T00:00:00Z"),
        vec![
            same("2026-12-03T09:00:00Z"),
            send("2026-11-30T09:00:00Z", "2026-12-03T09:30:00Z"),
        ]
    );
    assert!(window(&s, &changes, "2026-11-30T00:00:00Z", "2026-12-01T00:00:00Z").is_empty());
}

#[test]
fn moving_friday_to_tuesday_sends_it_once() {
    let s = daily();
    let changes = changed(
        &s,
        &[("2026-12-04T09:00:00Z", moved("2026-12-01T10:00:00Z"))],
    );
    let sends = window(&s, &changes, "2026-11-30T00:00:00Z", "2026-12-07T00:00:00Z");
    assert_eq!(
        sends,
        vec![
            same("2026-11-30T09:00:00Z"),
            same("2026-12-01T09:00:00Z"),
            send("2026-12-04T09:00:00Z", "2026-12-01T10:00:00Z"),
            same("2026-12-02T09:00:00Z"),
            same("2026-12-03T09:00:00Z"),
            same("2026-12-05T09:00:00Z"),
            same("2026-12-06T09:00:00Z"),
        ]
    );
    // Friday stays without it, and after Tuesday's 10:00 nothing is
    // owed before Wednesday.
    assert!(window(&s, &changes, "2026-12-04T00:00:00Z", "2026-12-05T00:00:00Z").is_empty());
    assert_eq!(
        next_agrees(&s, &changes, at("2026-12-01T10:00:00Z")),
        same("2026-12-02T09:00:00Z")
    );
    assert_eq!(
        next_agrees(&s, &changes, at("2026-12-03T09:00:00Z")),
        same("2026-12-05T09:00:00Z")
    );
}

#[test]
fn skipping_the_next_send_makes_the_one_after_next() {
    let s = daily();
    let changes = changed(&s, &[("2026-11-30T09:00:00Z", SendChange::Skip)]);
    assert_eq!(
        next_agrees(&s, &changes, monday_morning()),
        same("2026-12-01T09:00:00Z")
    );
    assert!(window(&s, &changes, "2026-11-30T00:00:00Z", "2026-12-01T00:00:00Z").is_empty());
}

#[test]
fn a_send_moved_into_the_next_week_leaves_this_one() {
    let s = daily();
    let changes = changed(
        &s,
        &[("2026-12-04T09:00:00Z", moved("2026-12-07T10:00:00Z"))],
    );
    let this_week = window(&s, &changes, "2026-11-30T00:00:00Z", "2026-12-07T00:00:00Z");
    assert_eq!(this_week.len(), 6);
    assert!(
        !this_week
            .iter()
            .any(|s| s.nominal == at("2026-12-04T09:00:00Z"))
    );
    assert_eq!(
        window(&s, &changes, "2026-12-07T00:00:00Z", "2026-12-08T00:00:00Z"),
        vec![
            same("2026-12-07T09:00:00Z"),
            send("2026-12-04T09:00:00Z", "2026-12-07T10:00:00Z"),
        ]
    );
    assert_eq!(
        next_agrees(&s, &changes, at("2026-12-03T09:00:00Z")),
        same("2026-12-05T09:00:00Z")
    );
}

#[test]
fn moving_a_send_again_changes_the_same_send() {
    let s = daily();
    let mut changes = changed(
        &s,
        &[
            ("2026-11-30T09:00:00Z", moved("2026-12-03T09:30:00Z")),
            ("2026-11-30T09:00:00Z", moved("2026-12-02T12:00:00Z")),
        ],
    );
    assert_eq!(
        changes.iter().collect::<Vec<_>>(),
        vec![(at("2026-11-30T09:00:00Z"), moved("2026-12-02T12:00:00Z"))]
    );
    assert_eq!(
        window(&s, &changes, "2026-12-03T00:00:00Z", "2026-12-04T00:00:00Z"),
        vec![same("2026-12-03T09:00:00Z")]
    );
    // Moved back to its own time, it is unchanged again.
    changes
        .set(
            &s,
            at("2026-11-30T09:00:00Z"),
            moved("2026-11-30T09:00:00Z"),
            monday_morning(),
        )
        .unwrap();
    assert!(changes.is_empty());
}

#[test]
fn two_sends_at_one_time_are_refused() {
    let s = daily();
    let mut changes = changed(
        &s,
        &[("2026-11-30T09:00:00Z", moved("2026-12-03T09:30:00Z"))],
    );
    let before = changes.clone();
    let mut refused = |nominal: &str, change: SendChange| {
        let result = changes.set(&s, at(nominal), change, monday_morning());
        assert!(result.is_err(), "{nominal} {change:?} is refused");
    };
    // Onto a send at its own time, and onto a moved one.
    refused("2026-12-04T09:00:00Z", moved("2026-12-01T09:00:00Z"));
    refused("2026-12-04T09:00:00Z", moved("2026-12-03T09:30:00Z"));
    // Not a send of the schedule; a time that has come; a send that is due.
    refused("2026-12-04T09:01:00Z", SendChange::Skip);
    refused("2026-12-04T09:00:00Z", moved("2026-11-30T07:00:00Z"));
    let mut late = before.clone();
    assert!(
        late.set(
            &s,
            at("2026-12-01T09:00:00Z"),
            SendChange::Skip,
            at("2026-12-01T09:00:00Z")
        )
        .is_err()
    );
    assert_eq!(changes, before, "a refused change leaves the changes");
    // Onto a send that itself moved away, there is room.
    changes
        .set(
            &s,
            at("2026-12-01T09:00:00Z"),
            SendChange::Skip,
            monday_morning(),
        )
        .unwrap();
    changes
        .set(
            &s,
            at("2026-12-04T09:00:00Z"),
            moved("2026-12-01T09:00:00Z"),
            monday_morning(),
        )
        .unwrap();
    // The same send changed twice in one list; an interval; a zone the
    // node would read as its own.
    let skip = (at("2026-12-01T09:00:00Z"), SendChange::Skip);
    assert!(SendChanges::new(&s, [skip, skip]).is_err());
    let interval = Schedule {
        kind: "interval".into(),
        every_minutes: 60,
        ..Schedule::default()
    };
    assert!(SendChanges::new(&interval, [skip]).is_err());
    assert!(SendChanges::new(&cron("0 9 * * *", "Local"), [skip]).is_err());
    assert!(SendChanges::new(&interval, []).is_ok());
}

/// Twelve sends a day are listed; a send moved in makes thirteen, a band,
/// and moved back the day is listed again. A day of thirteen with one
/// skipped is twelve, not a band.
#[test]
fn a_moved_send_crosses_the_band_both_ways() {
    let now = at("2026-11-29T12:00:00Z");
    let twelve = cron("0 0-11 * * *", "UTC");
    let shape = |s: &Schedule, changes: &SendChanges| -> Vec<(bool, usize)> {
        sends_by_day(s, changes, None, &[], now, &week())
            .iter()
            .map(|d| (d.frequent, d.coming.len()))
            .collect()
    };
    let none = SendChanges::default();
    assert!(shape(&twelve, &none).iter().all(|d| *d == (false, 12)));
    let tuesday_five = at("2026-12-01T05:00:00Z");
    let mut changes = none.clone();
    changes
        .set(&twelve, tuesday_five, moved("2026-11-30T15:00:00Z"), now)
        .unwrap();
    let days = shape(&twelve, &changes);
    assert_eq!(days[0], (true, 0));
    assert_eq!(days[1], (false, 11));
    changes
        .set(&twelve, tuesday_five, SendChange::MoveTo(tuesday_five), now)
        .unwrap();
    assert_eq!(shape(&twelve, &changes), shape(&twelve, &none));

    let thirteen = cron("0 0-12 * * *", "UTC");
    assert!(shape(&thirteen, &none).iter().all(|d| *d == (true, 0)));
    let monday_five = at("2026-11-30T05:00:00Z");
    let changes = SendChanges::new(&thirteen, [(monday_five, SendChange::Skip)]).unwrap();
    let monday = &sends_by_day(&thirteen, &changes, None, &[], now, &week())[0];
    assert!(!monday.frequent);
    assert_eq!(monday.coming.len(), LISTED_A_DAY);
    assert!(!monday.coming.iter().any(|s| s.nominal == monday_five));
}

/// A send every minute: changes are counted in, and a day still costs
/// only as many sends as its band needs.
#[test]
fn a_frequent_day_keeps_its_changes_and_its_bound() {
    let s = cron("* * * * *", "UTC");
    let now = at("2026-11-29T12:00:00Z");
    let mut changes = SendChanges::default();
    for minute in 0..3 {
        let nominal = at(&format!("2026-12-01T00:0{minute}:00Z"));
        changes.set(&s, nominal, SendChange::Skip, now).unwrap();
    }
    // A minute's send moved between minutes.
    changes
        .set(
            &s,
            at("2026-12-01T10:00:00Z"),
            moved("2026-12-01T00:04:30Z"),
            now,
        )
        .unwrap();
    let (sends, short) = effective_between(
        &s,
        &changes,
        None,
        at("2026-12-01T00:00:00Z"),
        at("2026-12-02T00:00:00Z"),
        4,
    );
    assert_eq!(
        sends,
        vec![
            same("2026-12-01T00:03:00Z"),
            same("2026-12-01T00:04:00Z"),
            send("2026-12-01T10:00:00Z", "2026-12-01T00:04:30Z"),
            same("2026-12-01T00:05:00Z"),
        ]
    );
    assert!(short);
    let days = sends_by_day(&s, &changes, None, &[], now, &week());
    assert!(days.iter().all(|d| d.frequent && d.coming.is_empty()));
}

/// A schedule in Helsinki read in UTC days: a send lands on the viewer's
/// day it goes on, moved or not.
#[test]
fn a_moved_send_lands_on_the_viewers_day() {
    let s = cron("0 1 * * *", "Europe/Helsinki");
    let now = at("2026-11-29T12:00:00Z");
    // Helsinki's Tuesday 01:00 is Monday 23:00 UTC; moved to Tuesday
    // 10:00 in Helsinki, 08:00 UTC.
    let changes = SendChanges::new(
        &s,
        [(at("2026-11-30T23:00:00Z"), moved("2026-12-01T08:00:00Z"))],
    )
    .unwrap();
    let days = sends_by_day(&s, &changes, None, &[], now, &week());
    assert!(days[0].coming.is_empty());
    assert_eq!(
        days[1].coming,
        vec![
            send("2026-11-30T23:00:00Z", "2026-12-01T08:00:00Z"),
            same("2026-12-01T23:00:00Z"),
        ]
    );
}

/// Helsinki's 03:30 on 2026-10-25 comes twice, at 00:30 and 01:30 UTC, as
/// its clocks go back: two sends, each changed on its own.
#[test]
fn the_twins_of_a_repeated_hour_are_two_sends() {
    let s = cron("30 3 * * *", "Europe/Helsinki");
    let now = at("2026-10-24T12:00:00Z");
    let (first, second) = (at("2026-10-25T00:30:00Z"), at("2026-10-25T01:30:00Z"));
    let day = ("2026-10-25T00:00:00Z", "2026-10-26T00:00:00Z");
    let none = SendChanges::default();
    assert_eq!(
        window(&s, &none, day.0, day.1),
        vec![same("2026-10-25T00:30:00Z"), same("2026-10-25T01:30:00Z")]
    );
    let mut changes = none.clone();
    changes
        .set(&s, second, moved("2026-10-25T08:00:00Z"), now)
        .unwrap();
    assert_eq!(changes.get(first), None);
    assert_eq!(
        window(&s, &changes, day.0, day.1),
        vec![
            same("2026-10-25T00:30:00Z"),
            send("2026-10-25T01:30:00Z", "2026-10-25T08:00:00Z"),
        ]
    );
    assert_eq!(
        next_agrees(&s, &changes, first),
        send("2026-10-25T01:30:00Z", "2026-10-25T08:00:00Z")
    );
    let mut changes = none;
    changes.set(&s, first, SendChange::Skip, now).unwrap();
    assert_eq!(
        window(&s, &changes, day.0, day.1),
        vec![same("2026-10-25T01:30:00Z")]
    );
}
