//! When a prompt fires: an interval, five cron fields read in an IANA time
//! zone, as CHROTE's `schedule.go` reads them (both day fields must match;
//! 7 is Sunday too), or once, at one time (Ahjo's own). The node keeps each prompt's next send by it, and the app
//! lays out the coming week by it, so both read a schedule the same way.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::Schedule;

/// Why a schedule does not read, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid(pub String);

impl Invalid {
    pub fn new(m: impl Into<String>) -> Invalid {
        Invalid(m.into())
    }
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Trims and defaults the fields, and checks that the trigger can name a
/// future send.
pub fn normalize(mut s: Schedule) -> Result<Schedule, Invalid> {
    s.kind = s.kind.trim().to_lowercase();
    s.expression = s.expression.trim().to_string();
    s.timezone = s.timezone.trim().to_string();
    s.duration = s.duration.trim().to_string();
    if s.timezone.is_empty() {
        s.timezone = "Local".into();
    }
    match s.kind.as_str() {
        "interval" => {
            interval(&s)?;
        }
        "cron" => {
            if s.expression.is_empty() {
                return Err(Invalid::new("cron expression is required"));
            }
            zone(&s.timezone)?;
            Cron::parse(&s.expression)?;
        }
        "once" => {
            if s.at.is_none() {
                return Err(Invalid::new("a once schedule needs its time, at"));
            }
            zone(&s.timezone)?;
        }
        _ => return Err(Invalid::new("schedule type must be interval, cron or once")),
    }
    Ok(s)
}

/// The next firing strictly after `after`. A once whose time is not after
/// `after` has none: [`Invalid`] says it has passed ([`passed`]).
pub fn next_send(s: &Schedule, after: Timestamp) -> Result<Timestamp, Invalid> {
    let s = normalize(s.clone())?;
    if let Some(at) = once(&s) {
        return if at > after {
            Ok(at)
        } else {
            Err(Invalid::new(PASSED))
        };
    }
    if s.kind == "interval" {
        return after
            .checked_add(interval(&s)?)
            .map_err(|_| Invalid::new("interval is too long"));
    }
    let tz = zone(&s.timezone)?;
    let cron = Cron::parse(&s.expression)?;
    let until = after
        .checked_add(SignedDuration::from_hours(5 * 366 * 24))
        .unwrap_or(Timestamp::MAX);
    cron.next(&tz, after, until)
        .ok_or_else(|| Invalid::new("cron expression has no match in the next five years"))
}

/// Every firing in `[from, until)`, the first at `first` where it is known
/// (a prompt's `next_send`, which may differ from the schedule's own reading
/// after a missed send); at most `most`, which also says when it stopped
/// short. An interval keeps the phase of a `first` before `from`: its sends
/// fall whole steps after it. A schedule that does not read fires never.
pub fn sends_between(
    s: &Schedule,
    first: Option<Timestamp>,
    from: Timestamp,
    until: Timestamp,
    most: usize,
) -> (Vec<Timestamp>, bool) {
    let mut out = vec![];
    let Ok(s) = normalize(s.clone()) else {
        return (out, false);
    };
    if let Some(at) = once(&s) {
        if from <= at && at < until && most > 0 {
            out.push(at);
        }
        return (out, false);
    }
    let mut at = match first {
        Some(at) if at >= from => Some(at),
        _ => from
            .checked_sub(SignedDuration::from_secs(1))
            .ok()
            .and_then(|before| next_send(&s, before).ok()),
    };
    if s.kind == "interval" {
        let Ok(step) = interval(&s) else {
            return (out, false);
        };
        if let Some(first) = first.filter(|f| *f < from) {
            at = in_phase(first, step, from);
        }
        while let Some(t) = at.filter(|t| *t < until) {
            if out.len() == most {
                return (out, true);
            }
            out.push(t);
            at = t.checked_add(step).ok();
        }
        return (out, false);
    }
    let (Ok(tz), Ok(cron)) = (zone(&s.timezone), Cron::parse(&s.expression)) else {
        return (out, false);
    };
    while let Some(t) = at.filter(|t| *t < until) {
        if out.len() == most {
            return (out, true);
        }
        out.push(t);
        at = cron.next(&tz, t, until);
    }
    (out, false)
}

/// The most sends a day of a prompt lists one by one. A day with more,
/// kept and coming, is frequent: it is drawn as one band.
pub const LISTED_A_DAY: usize = 12;

/// One day of a prompt's sends, as [`sends_by_day`] gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaySends {
    /// More than [`LISTED_A_DAY`] kept and coming sends fall in the day.
    pub frequent: bool,
    /// Its coming sends from now on, every one; none on a frequent day.
    pub coming: Vec<Timestamp>,
}

/// A prompt's sends in each of `days` (`[start, end)`, in order): its
/// `kept` sends (the node's record of its recent ones) and the schedule's
/// coming ones from `now`, the first at `first` where the node knows it.
/// Every day reads one phase: an interval falls whole steps after `first`,
/// else after the schedule's own first coming send in the days. Each day
/// is worked out only as far as a band needs, so a prompt every minute
/// costs a few sends a day; no past send is made up, so a day with no kept
/// send and nothing coming is empty.
pub fn sends_by_day(
    s: &Schedule,
    first: Option<Timestamp>,
    kept: &[Timestamp],
    now: Timestamp,
    days: &[(Timestamp, Timestamp)],
) -> Vec<DaySends> {
    let (Some(from), Some(until)) = (days.first().map(|d| d.0), days.last().map(|d| d.1)) else {
        return vec![];
    };
    let start = now.max(from);
    let coming = !passed(s, now);
    let first = first.or_else(|| sends_between(s, None, start, until, 1).0.first().copied());
    days.iter()
        .map(|&(open, close)| {
            let kept = kept.iter().filter(|t| open <= **t && **t < close).count();
            let open = open.max(start);
            let coming = if coming && open < close {
                sends_between(s, first, open, close, LISTED_A_DAY + 1).0
            } else {
                vec![]
            };
            if kept + coming.len() > LISTED_A_DAY {
                DaySends {
                    frequent: true,
                    coming: vec![],
                }
            } else {
                DaySends {
                    frequent: false,
                    coming,
                }
            }
        })
        .collect()
}

/// The first time at or after `from` a whole number of `step`s after
/// `first`.
fn in_phase(first: Timestamp, step: SignedDuration, from: Timestamp) -> Option<Timestamp> {
    let (gap, step) = (from.duration_since(first).as_nanos(), step.as_nanos());
    if step <= 0 {
        return None;
    }
    let steps = (gap + step - 1) / step;
    let nanos = i64::try_from(steps.checked_mul(step)?).ok()?;
    first.checked_add(SignedDuration::from_nanos(nanos)).ok()
}

/// Why a once whose time has come has no next send.
pub const PASSED: &str = "it sends once, and its time has passed";

/// A once schedule's one time.
pub fn once(s: &Schedule) -> Option<Timestamp> {
    (s.kind.trim().eq_ignore_ascii_case("once"))
        .then_some(s.at)
        .flatten()
}

/// Whether a schedule sends once and its time is not after `now`: it will
/// never send on its own again.
pub fn passed(s: &Schedule, now: Timestamp) -> bool {
    once(s).is_some_and(|at| at <= now)
}

/// An interval schedule's length.
pub fn interval(s: &Schedule) -> Result<SignedDuration, Invalid> {
    if s.every_minutes < 0 {
        return Err(Invalid::new("interval every_minutes must be positive"));
    }
    if s.every_minutes > 0 {
        return Ok(SignedDuration::from_mins(s.every_minutes));
    }
    if s.duration.is_empty() {
        return Err(Invalid::new(
            "interval every_minutes or duration is required",
        ));
    }
    match go_duration(&s.duration) {
        Some(d) if d.is_positive() => Ok(d),
        _ => Err(Invalid::new(
            "interval duration must be a positive duration",
        )),
    }
}

/// The zone a schedule names; `Local` (or nothing) is the node's own.
pub fn zone(name: &str) -> Result<TimeZone, Invalid> {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("local") {
        return Ok(TimeZone::system());
    }
    ahjo_core::zone::named(name).ok_or_else(|| Invalid::new(format!("invalid timezone {name:?}")))
}

/// Go's `time.ParseDuration`: decimal numbers with units, `1h30m`, `90s`.
fn go_duration(text: &str) -> Option<SignedDuration> {
    let (negative, mut rest) = match text.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if rest == "0" {
        return Some(SignedDuration::ZERO);
    }
    if rest.is_empty() {
        return None;
    }
    let mut nanos: f64 = 0.;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let value: f64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let unit_end = rest
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(rest.len());
        let scale = match &rest[..unit_end] {
            "ns" => 1.,
            "us" | "µs" | "μs" => 1e3,
            "ms" => 1e6,
            "s" => 1e9,
            "m" => 60e9,
            "h" => 3600e9,
            _ => return None,
        };
        rest = &rest[unit_end..];
        nanos += value * scale;
    }
    let nanos = if negative { -nanos } else { nanos };
    (nanos.abs() < 9.2e18).then(|| SignedDuration::from_nanos(nanos as i64))
}

struct Cron {
    minute: Field,
    hour: Field,
    day: Field,
    month: Field,
    week: Field,
}

/// `None` is `*`; otherwise the values that match.
struct Field(Option<Vec<bool>>);

impl Cron {
    fn parse(expression: &str) -> Result<Cron, Invalid> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(Invalid::new("cron expression must have five fields"));
        }
        let field = |i: usize, name: &str, min, max, sunday| {
            Field::parse(fields[i], min, max, sunday)
                .map_err(|e| Invalid::new(format!("invalid cron {name}: {e}")))
        };
        Ok(Cron {
            minute: field(0, "minute", 0, 59, false)?,
            hour: field(1, "hour", 0, 23, false)?,
            day: field(2, "day-of-month", 1, 31, false)?,
            month: field(3, "month", 1, 12, false)?,
            week: field(4, "day-of-week", 0, 7, true)?,
        })
    }

    /// The first minute strictly after `after` and before `until` that
    /// matches, read in `tz`. It walks absolute minutes, so a minute a
    /// clock change skips never matches, as in CHROTE; a day or an hour
    /// that cannot match is stepped over whole.
    fn next(&self, tz: &TimeZone, after: Timestamp, until: Timestamp) -> Option<Timestamp> {
        let minute = after.as_second().div_euclid(60) * 60 + 60;
        let mut at = Timestamp::from_second(minute).ok()?;
        while at < until {
            let local = at.to_zoned(tz.clone());
            let day = self.day.has(local.day() as usize)
                && self.month.has(local.month() as usize)
                && self
                    .week
                    .has(local.weekday().to_sunday_zero_offset() as usize);
            if !day {
                let midnight = local.date().tomorrow().ok()?.to_zoned(tz.clone()).ok()?;
                at = midnight
                    .timestamp()
                    .max(at.checked_add(SignedDuration::from_mins(1)).ok()?);
                continue;
            }
            if !self.hour.has(local.hour() as usize) {
                at = at
                    .checked_add(SignedDuration::from_mins(60 - local.minute() as i64))
                    .ok()?;
                continue;
            }
            if self.minute.has(local.minute() as usize) {
                return Some(at);
            }
            at = at.checked_add(SignedDuration::from_mins(1)).ok()?;
        }
        None
    }
}

impl Field {
    fn has(&self, v: usize) -> bool {
        match &self.0 {
            None => true,
            Some(values) => values.get(v).copied().unwrap_or(false),
        }
    }

    fn parse(raw: &str, min: usize, max: usize, sunday: bool) -> Result<Field, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("empty field".into());
        }
        if raw == "*" {
            return Ok(Field(None));
        }
        let mut values = vec![false; max + 1];
        for token in raw.split(',') {
            let token = token.trim();
            if token.is_empty() {
                return Err("empty list item".into());
            }
            let (base, step) = match token.split_once('/') {
                Some((base, step)) => {
                    let step: usize = step
                        .parse()
                        .ok()
                        .filter(|s| *s > 0)
                        .ok_or_else(|| format!("invalid step {token:?}"))?;
                    (base, step)
                }
                None => (token, 1),
            };
            let (start, end) = if base == "*" {
                (min, max)
            } else if let Some((a, b)) = base.split_once('-') {
                if a.is_empty() || b.is_empty() || b.contains('-') {
                    return Err(format!("invalid range {token:?}"));
                }
                let a = a
                    .parse()
                    .map_err(|_| format!("invalid range start {token:?}"))?;
                let b = b
                    .parse()
                    .map_err(|_| format!("invalid range end {token:?}"))?;
                (a, b)
            } else if !base.is_empty() {
                let v = base
                    .parse()
                    .map_err(|_| format!("invalid value {token:?}"))?;
                (v, v)
            } else {
                return Err(format!("invalid token {token:?}"));
            };
            if start < min || start > max || end < min || end > max || start > end {
                return Err(format!("value out of range {token:?}"));
            }
            for v in (start..=end).step_by(step) {
                values[if sunday && v == 7 { 0 } else { v }] = true;
            }
        }
        Ok(Field(Some(values)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn sched(kind: &str, expression: &str, every: i64) -> Schedule {
        Schedule {
            kind: kind.into(),
            expression: expression.into(),
            timezone: "UTC".into(),
            every_minutes: every,
            duration: String::new(),
            at: None,
        }
    }

    fn once_at(when: &str) -> Schedule {
        Schedule {
            kind: "once".into(),
            timezone: "Europe/Helsinki".into(),
            at: Some(at(when)),
            ..Schedule::default()
        }
    }

    /// A once sends at its time and never after it; in a window it is one
    /// send, or none outside the window.
    #[test]
    fn a_once_sends_one_time() {
        let s = once_at("2026-12-04T07:00:00Z");
        assert_eq!(
            next_send(&s, at("2026-12-03T00:00:00Z")),
            Ok(at("2026-12-04T07:00:00Z"))
        );
        assert_eq!(
            next_send(&s, at("2026-12-04T07:00:00Z")),
            Err(Invalid::new(PASSED))
        );
        assert!(passed(&s, at("2026-12-04T07:00:00Z")));
        assert!(!passed(&s, at("2026-12-04T06:59:59Z")));
        let week = |from, until| sends_between(&s, None, at(from), at(until), 10).0;
        assert_eq!(
            week("2026-12-01T00:00:00Z", "2026-12-08T00:00:00Z"),
            vec![at("2026-12-04T07:00:00Z")]
        );
        assert!(week("2026-12-05T00:00:00Z", "2026-12-12T00:00:00Z").is_empty());
    }

    /// An interval's first send before the window keeps its phase: the
    /// window's sends fall whole steps after it.
    #[test]
    fn an_interval_keeps_the_phase_of_a_first_before_the_window() {
        let s = sched("interval", "", 1440);
        let first = Some(at("2026-12-03T15:00:00Z"));
        let sends = |from, until| sends_between(&s, first, at(from), at(until), 10).0;
        assert_eq!(
            sends("2026-12-05T00:00:00Z", "2026-12-06T00:00:00Z"),
            vec![at("2026-12-05T15:00:00Z")]
        );
        assert_eq!(
            sends("2026-12-05T15:00:00Z", "2026-12-05T15:00:01Z"),
            vec![at("2026-12-05T15:00:00Z")],
            "a send at the window's start is in it"
        );
    }

    /// The week of 2026-11-30 in UTC, day by day.
    fn week() -> Vec<(Timestamp, Timestamp)> {
        let monday = at("2026-11-30T00:00:00Z");
        (0..7)
            .map(|d| {
                let day = |n: i64| {
                    monday
                        .checked_add(SignedDuration::from_hours(24 * n))
                        .unwrap()
                };
                (day(d), day(d + 1))
            })
            .collect()
    }

    /// Thursday noon, the week's now.
    fn now() -> Timestamp {
        at("2026-12-03T12:00:00Z")
    }

    #[test]
    fn a_prompt_every_minute_is_frequent_on_each_coming_day_at_a_bounded_cost() {
        let s = sched("cron", "* * * * *", 0);
        let days = sends_by_day(&s, Some(at("2026-12-03T12:01:00Z")), &[], now(), &week());
        let frequent: Vec<bool> = days.iter().map(|d| d.frequent).collect();
        // Nothing kept before now, so no band is made up there.
        assert_eq!(frequent, [false, false, false, true, true, true, true]);
        assert!(days.iter().all(|d| d.coming.is_empty()));
    }

    #[test]
    fn a_daily_interval_keeps_its_time_of_day_from_day_to_day() {
        let s = sched("interval", "", 1440);
        let times = |first: Option<Timestamp>| -> Vec<String> {
            sends_by_day(&s, first, &[], now(), &week())
                .into_iter()
                .flat_map(|d| {
                    assert!(!d.frequent);
                    d.coming
                })
                .map(|t| t.strftime("%a %H:%M:%S").to_string())
                .collect()
        };
        // The node's next send is the phase of every day after it.
        assert_eq!(
            times(Some(at("2026-12-03T15:00:00Z"))),
            [
                "Thu 15:00:00",
                "Fri 15:00:00",
                "Sat 15:00:00",
                "Sun 15:00:00"
            ]
        );
        // Without one, the schedule's own first coming send is: a step
        // after the second before now.
        assert_eq!(
            times(None),
            ["Fri 11:59:59", "Sat 11:59:59", "Sun 11:59:59"]
        );
    }

    #[test]
    fn a_day_is_frequent_by_its_kept_and_coming_sends_together() {
        // Every two hours from 13:00: Thursday holds six coming sends.
        let s = sched("cron", "0 1-23/2 * * *", 0);
        let first = Some(at("2026-12-03T13:00:00Z"));
        let hourly = |day: &str, hours: std::ops::Range<i64>| -> Vec<Timestamp> {
            hours
                .map(|h| {
                    at(&format!("{day}T00:00:00Z"))
                        .checked_add(SignedDuration::from_mins(h * 40))
                        .unwrap()
                })
                .collect()
        };
        // Tuesday kept 16 sends; Thursday's morning 7, with six to come.
        let mut kept = hourly("2026-12-01", 0..16);
        kept.extend(hourly("2026-12-03", 0..7));
        let days = sends_by_day(&s, first, &kept, now(), &week());
        let seen: Vec<(bool, usize)> = days.iter().map(|d| (d.frequent, d.coming.len())).collect();
        assert_eq!(
            seen,
            [
                (false, 0),
                (true, 0),
                (false, 0),
                (true, 0),
                (false, 12),
                (false, 12),
                (false, 12),
            ],
            "Monday kept nothing and Wednesday nothing: no band"
        );
        // Thursday's coming sends alone are listed when it kept few.
        let days = sends_by_day(&s, first, &kept[..18], now(), &week());
        assert_eq!((days[3].frequent, days[3].coming.len()), (false, 6));
    }

    #[test]
    fn a_once_needs_its_time() {
        let s = Schedule {
            kind: "once".into(),
            ..Schedule::default()
        };
        assert_eq!(
            normalize(s),
            Err(Invalid::new("a once schedule needs its time, at"))
        );
    }

    /// CHROTE's TestNextRunComputesIntervalAndCron.
    #[test]
    fn next_send_computes_interval_and_cron() {
        let after = at("2026-06-27T14:29:30Z");
        assert_eq!(
            next_send(&sched("interval", "", 15), after).unwrap(),
            at("2026-06-27T14:44:30Z")
        );
        let cron = sched("cron", "30 14 * * *", 0);
        assert_eq!(next_send(&cron, after).unwrap(), at("2026-06-27T14:30:00Z"));
        assert_eq!(
            next_send(&cron, at("2026-06-27T14:30:00Z")).unwrap(),
            at("2026-06-28T14:30:00Z")
        );
    }

    /// CHROTE's TestValidateScheduleRejectsInvalidIntervalAndCron.
    #[test]
    fn validate_schedule_rejects_invalid_interval_and_cron() {
        let mut bad_duration = sched("interval", "", 0);
        bad_duration.duration = "soon".into();
        for s in [
            sched("interval", "", 0),
            sched("interval", "", -5),
            bad_duration,
            sched("cron", "* * * *", 0),
            sched("cron", "61 * * * *", 0),
            sched("solar", "sunrise", 0),
        ] {
            assert!(
                next_send(&s, at("2026-06-27T14:00:00Z")).is_err(),
                "{s:?} is refused"
            );
        }
    }

    #[test]
    fn cron_reads_its_zone_ranges_steps_and_sunday_as_seven() {
        let mut helsinki = sched("cron", "0 16 * * *", 0);
        helsinki.timezone = "Europe/Helsinki".into();
        // 16:00 in Helsinki in summer is 13:00 UTC.
        assert_eq!(
            next_send(&helsinki, at("2026-06-27T12:00:00Z")).unwrap(),
            at("2026-06-27T13:00:00Z")
        );
        // 2026-06-28 is a Sunday.
        assert_eq!(
            next_send(&sched("cron", "0 9 * * 7", 0), at("2026-06-27T00:00:00Z")).unwrap(),
            at("2026-06-28T09:00:00Z")
        );
        assert_eq!(
            next_send(
                &sched("cron", "*/20 9-10 * * 1-5", 0),
                at("2026-06-29T09:41:00Z")
            )
            .unwrap(),
            at("2026-06-29T10:00:00Z")
        );
        assert!(next_send(&sched("cron", "0 0 31 2 *", 0), at("2026-01-01T00:00:00Z")).is_err());
        let mut nowhere = helsinki.clone();
        nowhere.timezone = "Mars/Olympus".into();
        assert!(normalize(nowhere).is_err());
    }

    #[test]
    fn the_sends_in_a_week_start_at_the_known_next_send_and_stop_at_the_cap() {
        let from = at("2026-06-27T12:00:00Z");
        let until = at("2026-07-04T12:00:00Z");
        // Weekdays at 09:00: Mon 29 to Fri 3, five of them.
        let (sends, short) =
            sends_between(&sched("cron", "0 9 * * 1-5", 0), None, from, until, 100);
        assert_eq!(sends.first(), Some(&at("2026-06-29T09:00:00Z")));
        assert_eq!(sends.len(), 5);
        assert!(!short);
        // An interval counts from the node's next send, not from now.
        let (sends, _) = sends_between(
            &sched("interval", "", 60 * 24),
            Some(at("2026-06-27T18:30:00Z")),
            from,
            until,
            100,
        );
        assert_eq!(sends.first(), Some(&at("2026-06-27T18:30:00Z")));
        assert_eq!(sends.len(), 7);
        // Every minute is cut short and says so.
        let (sends, short) = sends_between(&sched("cron", "* * * * *", 0), None, from, until, 50);
        assert_eq!(sends.len(), 50);
        assert!(short);
        // A schedule that does not read fires never.
        let (sends, _) = sends_between(&sched("cron", "61 * * * *", 0), None, from, until, 50);
        assert!(sends.is_empty());
    }

    #[test]
    fn a_cron_send_falls_on_the_wall_clock_across_a_clock_change() {
        // Europe/Helsinki goes from +3 to +2 on 2026-10-25 at 04:00.
        let mut daily = sched("cron", "30 0 * * *", 0);
        daily.timezone = "Europe/Helsinki".into();
        let (sends, _) = sends_between(
            &daily,
            None,
            at("2026-10-24T12:00:00Z"),
            at("2026-10-27T12:00:00Z"),
            10,
        );
        assert_eq!(
            sends,
            vec![
                at("2026-10-24T21:30:00Z"),
                at("2026-10-25T22:30:00Z"),
                at("2026-10-26T22:30:00Z"),
            ]
        );
    }

    #[test]
    fn an_interval_may_be_a_go_duration() {
        let mut s = sched("interval", "", 0);
        s.duration = "1h30m".into();
        assert_eq!(
            next_send(&s, at("2026-06-27T14:00:00Z")).unwrap(),
            at("2026-06-27T15:30:00Z")
        );
        assert_eq!(go_duration("1.5s"), Some(SignedDuration::from_millis(1500)));
        assert_eq!(go_duration("10"), None);
    }
}
