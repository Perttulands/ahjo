//! What the Operations page shows, worked out from what it read: every
//! node's scheduled prompts, the host's timers and the relays' runs, as
//! [`Operation`]s (what happens and who does it) and their
//! [`Occurrence`]s in a window of time (each time it happened, is
//! happening or is coming). Each kind stays its owner's: a prompt's sends
//! are the node's record and its schedule, a timer's activations are
//! systemd's, a run is the relays'. Nothing is made up: a coming
//! occurrence is one its owner says will come.
//!
//! An operation that happens more often than every two hours is a band per day
//! ([`Band`]) rather than a mark for each time; its failures are still
//! placed one by one, as they are worth seeing.

use std::collections::BTreeMap;

use ahjo_app_kit::text::fuzzy;
use ahjo_app_kit::widgets::calendar::Days;
use ahjo_host_contract::{HostTimer, HostTimerResult, HostTimerScope};
use ahjo_relays_contract::RunSummary;
use ahjo_scheduled_contract::{SUCCESS, ScheduledPrompt, Target, schedule};
use jiff::{SignedDuration, Timestamp};

use crate::form;

/// What kind of thing happens: told on screen by its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A scheduled prompt, pasted into agents' sessions.
    Prompt,
    /// A systemd timer on the host, starting its service.
    Timer,
    /// A relay run.
    Run,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Prompt, Kind::Timer, Kind::Run];

    /// The kind's name in a filter.
    pub fn plural(self) -> &'static str {
        match self {
            Kind::Prompt => "Prompts",
            Kind::Timer => "Timers",
            Kind::Run => "Runs",
        }
    }
}

/// Where one time stands: told on screen by its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    Failed,
    Running,
    /// Waits for the user: a held prompt, a run at a user gate or blocked.
    NeedsUser,
    Coming,
    /// Would come, but its prompt is paused.
    Paused,
    /// Ended by someone before it finished (a run canceled or sent back).
    Stopped,
}

/// Which operation, on which node.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationKey {
    pub node: String,
    pub kind: Kind,
    /// The prompt's id, the timer's unit, the run's id.
    pub id: String,
}

/// Something that happens on its own: what and who, and its schedule.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub key: OperationKey,
    pub name: String,
    /// Who does it: the sessions a prompt goes to, the manager a timer
    /// belongs to, who started a run.
    pub who: String,
    /// What it does: the prompt, the timer's description, the run's input.
    pub what: String,
    /// When, in words: a prompt's schedule, a timer's triggers, when a
    /// run started.
    pub when: String,
    /// Why it will not happen as scheduled now (paused, held, off), or
    /// a run's status; empty when nothing stands in its way.
    pub status: String,
    /// Where it stands overall, for its row in a list.
    pub state: State,
    /// When it next happens, where its owner says.
    pub next: Option<Timestamp>,
}

/// One time an operation happens, happened or will happen.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub key: OperationKey,
    pub start: Timestamp,
    /// When it ended; the start for something instant (a send), now for
    /// something still running.
    pub end: Timestamp,
    pub state: State,
    /// What happened, in a few words ("Sent to 2 sessions", "exit 1").
    pub words: String,
}

/// An operation too frequent to mark one by one in a day: how often, and
/// how its times in that day went.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub key: OperationKey,
    pub name: String,
    pub words: String,
    pub failed: usize,
}

/// The window the page shows: its days, in the calendar's zone, and now.
#[derive(Clone, Debug)]
pub struct Window {
    pub days: Days,
    pub from: Timestamp,
    pub until: Timestamp,
    pub now: Timestamp,
}

impl Window {
    pub fn new(days: Days, now: Timestamp) -> Window {
        let (from, until) = days.span();
        Window {
            days,
            from,
            until,
            now,
        }
    }
}

/// What each node gave the page, as last read.
#[derive(Default)]
pub struct Read<'a> {
    pub prompts: Vec<(&'a str, &'a ScheduledPrompt)>,
    pub timers: Vec<(&'a str, &'a HostTimer)>,
    pub runs: Vec<(&'a str, &'a RunSummary)>,
}

/// Every operation, its occurrences in the window, and the frequent ones'
/// bands. Occurrences are oldest first.
#[derive(Default, Debug)]
pub struct Ops {
    pub operations: Vec<Operation>,
    pub occurrences: Vec<Occurrence>,
    /// The operations shown as bands, not marks: more than [`BUSY_DAY`]
    /// times in a day.
    pub frequent: Vec<OperationKey>,
    /// Spans in which an operation happens more often than its times were
    /// listed (a timer the node capped): its band covers them, saying so.
    pub unlisted: Vec<(OperationKey, Timestamp, Timestamp)>,
}

/// More times than this in one day (more often than every two hours)
/// makes an operation a band: its marks would fill the day.
pub const BUSY_DAY: usize = 12;
/// A day's coming sends are worked out only to here: one more than
/// [`BUSY_DAY`] already makes the operation a band, and a band needs no
/// more of them.
const MOST_A_DAY: usize = BUSY_DAY + 1;

impl Ops {
    pub fn gather(read: &Read, window: Window) -> Ops {
        let mut ops = Ops::default();
        for (node, prompt) in &read.prompts {
            ops.prompt(node, prompt, &window);
        }
        for (node, timer) in &read.timers {
            ops.timer(node, timer, &window);
        }
        for (node, run) in &read.runs {
            ops.run(node, run, &window);
        }
        ops.occurrences.sort_by_key(|o| (o.start, o.key.clone()));
        ops.operations.sort_by(|a, b| {
            a.next
                .is_none()
                .cmp(&b.next.is_none())
                .then(a.next.cmp(&b.next))
                .then(a.name.cmp(&b.name))
        });
        ops.frequent = ops.find_frequent(&window.days);
        ops
    }

    pub fn operation(&self, key: &OperationKey) -> Option<&Operation> {
        self.operations.iter().find(|o| &o.key == key)
    }

    /// The operations shown: those of the kinds kept that the query
    /// matches by name, who and what (forgiving a slip).
    pub fn shown(&self, query: &str, kinds: &[Kind]) -> Vec<&Operation> {
        let kept: Vec<&Operation> = self
            .operations
            .iter()
            .filter(|o| kinds.contains(&o.key.kind))
            .collect();
        if query.trim().is_empty() {
            return kept;
        }
        let mut found = fuzzy::filter(query, &kept, |o| {
            vec![o.name.as_str(), o.who.as_str(), o.what.as_str()]
        });
        found.sort_by_key(|f| f.index);
        found.into_iter().map(|f| kept[f.index]).collect()
    }

    fn prompt(&mut self, node: &str, p: &ScheduledPrompt, w: &Window) {
        let key = OperationKey {
            node: node.into(),
            kind: Kind::Prompt,
            id: p.id.clone(),
        };
        let status = if !p.held.is_empty() {
            format!("Held: {}", p.held)
        } else if !p.enabled {
            "Off".into()
        } else if p.paused {
            "Paused".into()
        } else {
            String::new()
        };
        let state = if !p.held.is_empty() {
            State::NeedsUser
        } else if !p.live() {
            State::Paused
        } else {
            match p.recent_sends.first() {
                Some(s) if s.status != SUCCESS => State::Failed,
                _ if p.next_send.is_some() => State::Coming,
                Some(_) => State::Done,
                None => State::Coming,
            }
        };
        let targets = p.targets.iter().map(Target::label).collect::<Vec<_>>();
        self.operations.push(Operation {
            key: key.clone(),
            name: p.name.clone(),
            who: targets.join(", "),
            what: p.prompt.clone(),
            when: form::describe(&p.schedule),
            status,
            state,
            next: p.next_send,
        });
        for send in &p.recent_sends {
            if send.started_at < w.from || send.started_at >= w.until {
                continue;
            }
            let state = if send.status == SUCCESS {
                State::Done
            } else {
                State::Failed
            };
            self.occurrences.push(Occurrence {
                key: key.clone(),
                start: send.started_at,
                end: send.finished_at.max(send.started_at),
                state,
                words: crate::state::Scheduled::sent_words(send, p.targets.len()),
            });
        }
        // Coming sends as the schedule reads them, from the node's next
        // send. A prompt that will not send (paused, off, or held until the
        // user acts) shows its would-be sends, in the state that says why.
        if schedule::passed(&p.schedule, w.now) {
            return;
        }
        let live = p.live() && p.held.is_empty();
        // One first send for every day, so an interval keeps its phase
        // from day to day: the node's next send, else the schedule's own
        // first in what is left of the window.
        let start = w.now.max(w.from);
        let first = if live { p.next_send } else { None }.or_else(|| {
            schedule::sends_between(&p.schedule, None, start, w.until, 1)
                .0
                .first()
                .copied()
        });
        // Day by day in the calendar's days, each worked out only as far
        // as a band needs: an every-minute prompt costs a few marks a day,
        // and no day is left without its band.
        let mut sends = vec![];
        for day in 0..w.days.count {
            let open = w.days.start_of(day).max(w.now).max(w.from);
            let close = w.days.start_of(day + 1).min(w.until);
            if open < close {
                sends
                    .extend(schedule::sends_between(&p.schedule, first, open, close, MOST_A_DAY).0);
            }
        }
        let (state, words) = if !p.held.is_empty() {
            (State::NeedsUser, format!("Held: {}", p.held))
        } else if !p.enabled {
            (State::Paused, "Would send, but off".into())
        } else if p.paused {
            (State::Paused, "Would send, but paused".into())
        } else {
            (State::Coming, "Will send".into())
        };
        for at in sends {
            self.occurrences.push(Occurrence {
                key: key.clone(),
                start: at,
                end: at,
                state,
                words: words.clone(),
            });
        }
    }

    fn timer(&mut self, node: &str, t: &HostTimer, w: &Window) {
        let key = OperationKey {
            node: node.into(),
            kind: Kind::Timer,
            id: t.unit.clone(),
        };
        let ms = |ms: u64| Timestamp::from_millisecond(ms as i64).ok();
        let last_past = t
            .activations
            .iter()
            .rev()
            .find(|a| a.result != HostTimerResult::Coming);
        let state = match last_past.map(|a| a.result) {
            Some(HostTimerResult::Running) => State::Running,
            Some(HostTimerResult::Failed) => State::Failed,
            _ if t.next.is_some() => State::Coming,
            Some(_) => State::Done,
            None => State::Coming,
        };
        let name = t.unit.strip_suffix(".timer").unwrap_or(&t.unit).to_string();
        self.operations.push(Operation {
            key: key.clone(),
            name,
            who: match t.scope {
                HostTimerScope::User => format!("{} (user)", t.service),
                HostTimerScope::System => format!("{} (system)", t.service),
            },
            what: t.description.clone(),
            when: timer_words(&t.triggers),
            status: t
                .journal_error
                .as_ref()
                .map(|e| format!("Its past could not be read: {e}"))
                .unwrap_or_default(),
            state,
            next: t.next.and_then(ms),
        });
        for a in &t.activations {
            let Some(start) = ms(a.start) else { continue };
            if start < w.from || start >= w.until {
                continue;
            }
            let (state, end, words) = match a.result {
                HostTimerResult::Coming => (State::Coming, start, "Will start".to_string()),
                HostTimerResult::Running => {
                    (State::Running, w.now.max(start), "Running now".into())
                }
                HostTimerResult::Done => (
                    State::Done,
                    a.end.and_then(ms).unwrap_or(start).max(start),
                    took("Done", start, a.end.and_then(ms)),
                ),
                HostTimerResult::Failed => {
                    let why = match (&a.failure, a.exit_status) {
                        (Some(f), Some(code)) if f == "exit-code" => format!("exit {code}"),
                        (Some(f), _) => f.clone(),
                        (None, Some(code)) => format!("exit {code}"),
                        (None, None) => "failed".into(),
                    };
                    (
                        State::Failed,
                        a.end.and_then(ms).unwrap_or(start).max(start),
                        took(&format!("Failed: {why}"), start, a.end.and_then(ms)),
                    )
                }
            };
            self.occurrences.push(Occurrence {
                key: key.clone(),
                start,
                end,
                state,
                words,
            });
        }
        // Where the node listed only some of its times, the rest of that
        // side of the window holds more of them: never drawn as times, but
        // its band says so there.
        let listed = |coming: bool| {
            t.activations
                .iter()
                .filter(move |a| (a.result == HostTimerResult::Coming) == coming)
                .filter_map(|a| ms(a.start))
        };
        if t.capped_past
            && let Some(earliest) = listed(false).min()
            && earliest > w.from
        {
            self.unlisted.push((key.clone(), w.from, earliest));
        }
        if t.capped_coming
            && t.next.is_some()
            && let Some(latest) = listed(true).max()
            && latest < w.until
        {
            self.unlisted.push((key.clone(), latest, w.until));
        }
    }

    fn run(&mut self, node: &str, r: &RunSummary, w: &Window) {
        let (Ok(start), Ok(updated)) = (
            r.started_at.parse::<Timestamp>(),
            r.updated_at.parse::<Timestamp>(),
        ) else {
            return;
        };
        let key = OperationKey {
            node: node.into(),
            kind: Kind::Run,
            id: r.run_id.clone(),
        };
        let state = match r.status.as_str() {
            "succeeded" | "picked" => State::Done,
            "failed" => State::Failed,
            "canceled" | "sent_back" => State::Stopped,
            "waiting_user" | "blocked" => State::NeedsUser,
            _ if r.r#final => State::Done,
            _ => State::Running,
        };
        let end = if r.r#final {
            updated.max(start)
        } else {
            w.now.max(start)
        };
        self.operations.push(Operation {
            key: key.clone(),
            name: format!("{} #{}", r.relay_slug, r.number),
            who: r.started_by.clone(),
            what: r.input_excerpt.clone(),
            when: "Started by hand".into(),
            status: run_status(&r.status).into(),
            state,
            next: None,
        });
        if start < w.until && end >= w.from {
            self.occurrences.push(Occurrence {
                key,
                start,
                end,
                state,
                words: took(run_status(&r.status), start, r.r#final.then_some(end)),
            });
        }
    }

    /// The operations with more than [`BUSY_DAY`] occurrences in one of
    /// the calendar's days, and those whose times were not all listed.
    fn find_frequent(&self, days: &Days) -> Vec<OperationKey> {
        let mut per_day: BTreeMap<(&OperationKey, usize), usize> = BTreeMap::new();
        for o in &self.occurrences {
            if let Some(day) = days.day_of(o.start) {
                *per_day.entry((&o.key, day)).or_default() += 1;
            }
        }
        let mut out: Vec<OperationKey> = per_day
            .into_iter()
            .filter(|(_, n)| *n > BUSY_DAY)
            .map(|((key, _), _)| key.clone())
            .chain(self.unlisted.iter().map(|(key, _, _)| key.clone()))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Whether an occurrence is drawn one by one: an operation that is not
    /// frequent, or a frequent one's failure.
    pub fn marked(&self, o: &Occurrence) -> bool {
        !self.frequent.contains(&o.key) || matches!(o.state, State::Failed | State::NeedsUser)
    }

    /// A frequent operation's band for the times in `[from, until)`.
    pub fn band(&self, key: &OperationKey, from: Timestamp, until: Timestamp) -> Option<Band> {
        let op = self.operation(key)?;
        let times: Vec<&Occurrence> = self
            .occurrences
            .iter()
            .filter(|o| &o.key == key && o.start >= from && o.start < until)
            .collect();
        let unlisted = self
            .unlisted
            .iter()
            .any(|(k, a, b)| k == key && *a < until && *b > from);
        if times.is_empty() && !unlisted {
            return None;
        }
        let failed = times.iter().filter(|o| o.state == State::Failed).count();
        let done = times.iter().filter(|o| o.state == State::Done).count();
        let mut words = op.when.clone();
        if done > 0 {
            words.push_str(&format!(" · {done} done"));
        }
        if failed > 0 {
            words.push_str(&format!(" · {failed} failed"));
        }
        if unlisted {
            words.push_str(" · not every time listed");
        }
        Some(Band {
            key: key.clone(),
            name: op.name.clone(),
            words,
            failed,
        })
    }
}

/// A timer's triggers in words: its calendar specs as written, a
/// monotonic one as "5min after boot".
fn timer_words(triggers: &[String]) -> String {
    let words: Vec<String> = triggers
        .iter()
        .map(|t| {
            let (what, value) = t.split_once('=').unwrap_or(("", t));
            match what {
                "OnCalendar" => value.to_string(),
                "OnBootSec" | "OnStartupSec" => format!("{value} after boot"),
                "OnUnitActiveSec" => format!("{value} after its last start"),
                "OnUnitInactiveSec" => format!("{value} after its last end"),
                "OnActiveSec" => format!("{value} after it was started"),
                _ => t.clone(),
            }
        })
        .collect();
    if words.is_empty() {
        "No trigger".into()
    } else {
        words.join("; ")
    }
}

/// A run's status in words.
fn run_status(status: &str) -> &str {
    match status {
        "succeeded" => "Succeeded",
        "picked" => "A result picked",
        "failed" => "Failed",
        "canceled" => "Canceled",
        "sent_back" => "Sent back",
        "waiting_user" => "Waiting for you",
        "blocked" => "Blocked",
        "running" => "Running",
        other => other,
    }
}

/// "Done in 4 s": what happened, and how long it took where it ended.
fn took(what: &str, start: Timestamp, end: Option<Timestamp>) -> String {
    let Some(end) = end else {
        return what.to_string();
    };
    let secs = end.duration_since(start).as_secs().max(0);
    let length = match secs {
        0 => return what.to_string(),
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min", (s + 30) / 60),
        s => {
            let d = SignedDuration::from_secs(s);
            format!("{} h {} min", d.as_hours(), (s % 3600) / 60)
        }
    };
    format!("{what} in {length}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_host_contract::HostTimerActivation;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// The week of 2026-11-30 in UTC, at noon on its Thursday.
    fn window() -> Window {
        week_in(jiff::tz::TimeZone::UTC)
    }

    fn week_in(zone: jiff::tz::TimeZone) -> Window {
        Window::new(
            Days::new(jiff::civil::date(2026, 11, 30), 7, zone),
            at("2026-12-03T12:00:00Z"),
        )
    }

    fn prompt(json: &str) -> ScheduledPrompt {
        serde_json::from_str(json).unwrap()
    }

    fn daily() -> ScheduledPrompt {
        prompt(
            r#"{"id":"tsk_1","name":"standup","prompt":"Say what you did","targets":[{"session_name":"ops"}],
            "schedule":{"type":"cron","expression":"0 9 * * *","timezone":"UTC"},
            "enabled":true,"paused":false,"next_send":"2026-12-04T09:00:00Z",
            "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z",
            "recent_sends":[
              {"id":"s2","trigger":"schedule","started_at":"2026-12-03T09:00:00Z","finished_at":"2026-12-03T09:00:02Z","status":"error","message":"session is gone","targets":[]},
              {"id":"s1","trigger":"schedule","started_at":"2026-12-02T09:00:00Z","finished_at":"2026-12-02T09:00:01Z","status":"success","targets":[]}]}"#,
        )
    }

    fn timer(activations: Vec<HostTimerActivation>) -> HostTimer {
        HostTimer {
            unit: "landmass-backup.timer".into(),
            scope: HostTimerScope::System,
            service: "landmass-backup.service".into(),
            description: "Back up the machine".into(),
            triggers: vec!["OnCalendar=*-*-* 05:30:00".into()],
            next: Some(at("2026-12-04T03:30:00Z").as_millisecond() as u64),
            last: None,
            activations,
            capped: false,
            capped_past: false,
            capped_coming: false,
            commands: vec![],
            journal_error: None,
        }
    }

    fn activation(start: &str, end: Option<&str>, result: HostTimerResult) -> HostTimerActivation {
        HostTimerActivation {
            start: at(start).as_millisecond() as u64,
            end: end.map(|e| at(e).as_millisecond() as u64),
            result,
            exit_status: (result == HostTimerResult::Failed).then_some(2),
            failure: (result == HostTimerResult::Failed).then(|| "exit-code".into()),
        }
    }

    #[test]
    fn a_prompts_sends_are_its_past_and_its_schedule_its_coming() {
        let p = daily();
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            window(),
        );
        let states: Vec<(Timestamp, State)> =
            ops.occurrences.iter().map(|o| (o.start, o.state)).collect();
        assert_eq!(
            states,
            vec![
                (at("2026-12-02T09:00:00Z"), State::Done),
                (at("2026-12-03T09:00:00Z"), State::Failed),
                (at("2026-12-04T09:00:00Z"), State::Coming),
                (at("2026-12-05T09:00:00Z"), State::Coming),
                (at("2026-12-06T09:00:00Z"), State::Coming),
            ]
        );
        assert!(ops.occurrences[1].words.contains("session is gone"));
        assert_eq!(
            ops.operations[0].state,
            State::Failed,
            "its last send failed"
        );
        assert_eq!(ops.operations[0].when, "Daily at 09:00");
    }

    #[test]
    fn a_prompt_that_will_not_send_shows_its_would_be_sends_and_why() {
        let mut p = daily();
        p.paused = true;
        p.next_send = None;
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            window(),
        );
        let coming: Vec<State> = ops
            .occurrences
            .iter()
            .filter(|o| o.start > window().now)
            .map(|o| o.state)
            .collect();
        assert_eq!(coming, vec![State::Paused; 3]);
        assert_eq!(ops.operations[0].status, "Paused");

        let mut held = daily();
        held.held = "session ops is another session now".into();
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &held)],
                ..Read::default()
            },
            window(),
        );
        assert_eq!(ops.operations[0].state, State::NeedsUser);
        let coming = |ops: &Ops| -> Vec<State> {
            ops.occurrences
                .iter()
                .filter(|o| o.start > window().now)
                .map(|o| o.state)
                .collect()
        };
        assert_eq!(
            coming(&ops),
            vec![State::NeedsUser; 3],
            "held until the user acts"
        );

        // Off, it is still drawn, its sends paused, not left out.
        let mut off = daily();
        off.enabled = false;
        off.next_send = None;
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &off)],
                ..Read::default()
            },
            window(),
        );
        assert_eq!(coming(&ops), vec![State::Paused; 3]);
        assert_eq!(ops.operations[0].status, "Off");
    }

    #[test]
    fn a_once_that_has_sent_has_nothing_coming() {
        let p = prompt(
            r#"{"id":"tsk_2","name":"review","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"once","at":"2026-12-02T07:00:00Z","timezone":"UTC"},
            "enabled":true,"paused":false,
            "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z",
            "recent_sends":[{"id":"s1","trigger":"schedule","started_at":"2026-12-02T07:00:00Z","finished_at":"2026-12-02T07:00:01Z","status":"success","targets":[]}]}"#,
        );
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            window(),
        );
        assert_eq!(ops.occurrences.len(), 1);
        assert_eq!(ops.occurrences[0].state, State::Done);
        assert_eq!(ops.operations[0].state, State::Done);
    }

    #[test]
    fn a_timers_activations_keep_their_result_and_length() {
        let t = timer(vec![
            activation(
                "2026-12-02T03:30:00Z",
                Some("2026-12-02T03:34:00Z"),
                HostTimerResult::Done,
            ),
            activation(
                "2026-12-03T03:30:00Z",
                Some("2026-12-03T03:30:20Z"),
                HostTimerResult::Failed,
            ),
            activation("2026-12-04T03:30:00Z", None, HostTimerResult::Coming),
        ]);
        let ops = Ops::gather(
            &Read {
                timers: vec![("n", &t)],
                ..Read::default()
            },
            window(),
        );
        let seen: Vec<(State, &str)> = ops
            .occurrences
            .iter()
            .map(|o| (o.state, o.words.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                (State::Done, "Done in 4 min"),
                (State::Failed, "Failed: exit 2 in 20 s"),
                (State::Coming, "Will start"),
            ]
        );
        assert_eq!(ops.occurrences[0].end, at("2026-12-02T03:34:00Z"));
        let op = &ops.operations[0];
        assert_eq!(
            (op.name.as_str(), op.state),
            ("landmass-backup", State::Failed)
        );
        assert_eq!(op.when, "*-*-* 05:30:00");
    }

    #[test]
    fn a_running_run_runs_until_now_and_a_waiting_one_needs_the_user() {
        let run = |status: &str, fin: bool| -> RunSummary {
            serde_json::from_value(serde_json::json!({
                "run_id": format!("run_{status}"), "number": 3, "status": status, "final": fin,
                "relay_slug": "nightly", "relay_id": "msn_n", "relay_rev": 1, "input_card_id": "i",
                "issue": "", "event_count": 4, "resume_allowed": false, "started_by": "user",
                "started_at": "2026-12-03T10:00:00Z", "updated_at": "2026-12-03T10:30:00Z",
                "input_excerpt": "Tidy the brain", "outputs": [], "sessions": []
            }))
            .unwrap()
        };
        let (running, waiting, canceled) = (
            run("running", false),
            run("waiting_user", false),
            run("canceled", true),
        );
        let ops = Ops::gather(
            &Read {
                runs: vec![("n", &running), ("n", &waiting), ("n", &canceled)],
                ..Read::default()
            },
            window(),
        );
        let get = |id: &str| ops.occurrences.iter().find(|o| o.key.id == id).unwrap();
        assert_eq!(
            (get("run_running").state, get("run_running").end),
            (State::Running, window().now)
        );
        assert_eq!(get("run_waiting_user").state, State::NeedsUser);
        assert_eq!(
            (get("run_canceled").state, get("run_canceled").end),
            (State::Stopped, at("2026-12-03T10:30:00Z"))
        );
        assert_eq!(
            ops.operation(&get("run_running").key).unwrap().name,
            "nightly #3"
        );
    }

    #[test]
    fn search_forgives_a_slip_and_kinds_hide_only_their_own() {
        let p = daily();
        let t = timer(vec![]);
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                timers: vec![("n", &t)],
                ..Read::default()
            },
            window(),
        );
        let names = |q: &str, kinds: &[Kind]| -> Vec<String> {
            ops.shown(q, kinds).iter().map(|o| o.name.clone()).collect()
        };
        assert_eq!(names("standpu", &Kind::ALL), vec!["standup"]);
        assert_eq!(names("backup", &Kind::ALL), vec!["landmass-backup"]);
        assert_eq!(names("", &[Kind::Timer]), vec!["landmass-backup"]);
        assert_eq!(names("", &Kind::ALL).len(), 2);
    }

    #[test]
    fn an_operation_more_often_than_every_two_hours_is_a_band_with_its_failures_marked() {
        let p = prompt(
            r#"{"id":"tsk_3","name":"poll","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"interval","every_minutes":30,"timezone":"UTC"},
            "enabled":true,"paused":false,"next_send":"2026-12-03T12:30:00Z",
            "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z",
            "recent_sends":[{"id":"s1","trigger":"schedule","started_at":"2026-12-03T11:30:00Z","finished_at":"2026-12-03T11:30:01Z","status":"error","targets":[]}]}"#,
        );
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            window(),
        );
        assert_eq!(ops.frequent.len(), 1);
        let marked: Vec<State> = ops
            .occurrences
            .iter()
            .filter(|o| ops.marked(o))
            .map(|o| o.state)
            .collect();
        assert_eq!(marked, vec![State::Failed]);
        let band = ops
            .band(
                &ops.frequent[0],
                at("2026-12-04T00:00:00Z"),
                at("2026-12-05T00:00:00Z"),
            )
            .unwrap();
        assert_eq!(band.words, "Every 30 minutes");
    }

    /// The days of the week shown, as `(from, until)`.
    fn each_day(w: &Window) -> Vec<(Timestamp, Timestamp)> {
        (0..w.days.count)
            .map(|d| (w.days.start_of(d), w.days.start_of(d + 1)))
            .collect()
    }

    #[test]
    fn an_every_minute_prompt_is_a_band_on_every_coming_day_at_a_bounded_cost() {
        // 10,080 sends a week; the cap that used to cut them at 2,000 left
        // the week's last days without a band.
        let p = prompt(
            r#"{"id":"tsk_m","name":"pulse","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"cron","expression":"* * * * *","timezone":"UTC"},
            "enabled":true,"paused":false,"next_send":"2026-12-03T12:01:00Z",
            "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z","recent_sends":[]}"#,
        );
        let w = window();
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            w.clone(),
        );
        assert_eq!(ops.frequent.len(), 1);
        let bands: Vec<bool> = each_day(&w)
            .into_iter()
            .map(|(from, until)| ops.band(&ops.frequent[0], from, until).is_some())
            .collect();
        // Thursday (now) to Sunday, each with its band; nothing before now.
        assert_eq!(bands, [false, false, false, true, true, true, true]);
        assert!(
            ops.occurrences.len() <= 4 * MOST_A_DAY,
            "a few a day, not every send: {}",
            ops.occurrences.len()
        );
    }

    #[test]
    fn a_prompt_is_counted_in_the_calendars_days_not_utcs() {
        // Every quarter hour from 00:00 to 03:45 on Fridays in Helsinki:
        // sixteen in Friday's column, but split eight and eight across
        // two UTC days (Thursday 22:00 UTC onwards), which kept it marks
        // crowding one column.
        let p = prompt(
            r#"{"id":"tsk_h","name":"night","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"cron","expression":"*/15 0-3 * * 5","timezone":"Europe/Helsinki"},
            "enabled":true,"paused":false,"next_send":"2026-12-03T22:00:00Z",
            "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z","recent_sends":[]}"#,
        );
        let w = week_in(jiff::tz::TimeZone::get("Europe/Helsinki").unwrap());
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &p)],
                ..Read::default()
            },
            w.clone(),
        );
        assert_eq!(ops.occurrences.len(), MOST_A_DAY, "a band's worth, no more");
        assert_eq!(ops.frequent.len(), 1, "sixteen in one Helsinki day");
        let friday = each_day(&w)[4];
        assert!(ops.band(&ops.frequent[0], friday.0, friday.1).is_some());
        let thursday = each_day(&w)[3];
        assert!(ops.band(&ops.frequent[0], thursday.0, thursday.1).is_none());
    }

    #[test]
    fn an_interval_keeps_its_time_of_day_from_day_to_day() {
        // Daily from Thursday 15:00, the node says; and every two hours
        // from 13:07, which is marks, not a band.
        let p = |id: &str, every: u32, next: &str| {
            prompt(&format!(
                r#"{{"id":"{id}","name":"{id}","prompt":"p","targets":[{{"session_name":"ops"}}],
                "schedule":{{"type":"interval","every_minutes":{every},"timezone":"UTC"}},
                "enabled":true,"paused":false,"next_send":"{next}",
                "created_at":"2026-11-01T00:00:00Z","updated_at":"2026-11-01T00:00:00Z","recent_sends":[]}}"#
            ))
        };
        let (daily, two) = (
            p("tsk_d", 1440, "2026-12-03T15:00:00Z"),
            p("tsk_t", 120, "2026-12-03T13:07:00Z"),
        );
        let ops = Ops::gather(
            &Read {
                prompts: vec![("n", &daily), ("n", &two)],
                ..Read::default()
            },
            window(),
        );
        let times = |id: &str| -> Vec<String> {
            ops.occurrences
                .iter()
                .filter(|o| o.key.id == id)
                .map(|o| o.start.strftime("%a %H:%M").to_string())
                .collect()
        };
        assert_eq!(
            times("tsk_d"),
            ["Thu 15:00", "Fri 15:00", "Sat 15:00", "Sun 15:00"]
        );
        let two = times("tsk_t");
        assert_eq!(two.len(), 6 + 12 * 3, "Thursday from 13:07, then every day");
        assert!(two.iter().all(|t| t.ends_with(":07")), "{two:?}");
        assert!(ops.frequent.is_empty());
    }

    #[test]
    fn a_capped_timers_unlisted_days_keep_its_band_and_say_so() {
        // The node listed the coming activations up to Friday noon only.
        let coming = |text: &str| HostTimerActivation {
            start: at(text).as_millisecond() as u64,
            end: None,
            result: HostTimerResult::Coming,
            exit_status: None,
            failure: None,
        };
        let mut t = timer(
            (0..20)
                .map(|i| {
                    let start = at("2026-12-04T09:00:00Z")
                        .checked_add(SignedDuration::from_mins(9 * i))
                        .unwrap();
                    coming(&start.to_string())
                })
                .collect(),
        );
        t.capped = true;
        t.capped_coming = true;
        let w = window();
        let ops = Ops::gather(
            &Read {
                timers: vec![("n", &t)],
                ..Read::default()
            },
            w.clone(),
        );
        assert_eq!(ops.frequent.len(), 1, "capped is frequent");
        let days: Vec<Option<String>> = each_day(&w)
            .into_iter()
            .map(|(from, until)| ops.band(&ops.frequent[0], from, until).map(|b| b.words))
            .collect();
        assert_eq!(days[..4], [None, None, None, None]);
        assert!(
            days[4]
                .as_deref()
                .unwrap()
                .ends_with("not every time listed")
        );
        assert!(
            days[5]
                .as_deref()
                .unwrap()
                .ends_with("not every time listed")
        );
        assert!(days[6].is_some());
        // No time is made up for the days it did not list.
        let after = at("2026-12-04T12:00:00Z");
        assert!(!ops.occurrences.iter().any(|o| o.start > after));
        // Not capped, the same list is a band on Friday alone.
        t.capped = false;
        t.capped_coming = false;
        let ops = Ops::gather(
            &Read {
                timers: vec![("n", &t)],
                ..Read::default()
            },
            w.clone(),
        );
        let (from, until) = each_day(&w)[5];
        assert!(ops.band(&ops.frequent[0], from, until).is_none());
    }
}
