//! A run in time, read from its ledger: each step's attempts while they
//! worked, a gate's wait for the user, the run's blocks until a resume, and
//! the moments between. The ledger is the only witness: what an agent did
//! inside its turn (a queue, a CI watch) is its conversation's to tell.
use crate::RunEvent;
use ahjo_relay_model::{
    MarkKind, RunTimeline, SpanEnd, SpanKind, TimelineMark, TimelineSpan, plain_reason,
};
use serde_json::Value;
use std::collections::BTreeMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// How close an output must follow a seat's second dispatch for the
/// dispatch to be the engine reattaching, not the brief sent again.
const REATTACH_MS: u64 = 5_000;

impl crate::Coordinator {
    /// Run `id` in time.
    pub fn timeline(&self, id: &str) -> Result<RunTimeline, crate::Error> {
        let unknown = || crate::Error::new("unknown_run", format!("run {id:?} not found"));
        let events = self
            .ledger(id)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::InvalidInput {
                    unknown()
                } else {
                    crate::error::io(error)
                }
            })?
            .read()
            .map_err(|error| {
                if error.code == "not_found" || error.code == "invalid_input" {
                    unknown()
                } else {
                    error
                }
            })?;
        Ok(project_timeline(id, &events))
    }
}

/// An attempt working now.
struct Open {
    attempt: i64,
    /// Since when, or `None` while the run stands blocked.
    from: Option<Clock>,
    /// A seat that had answered and was dispatched again: the mark it
    /// makes unless an output follows at once.
    sent_again: Option<TimelineMark>,
    answered: bool,
}

/// A time as the ledger wrote it and as milliseconds.
#[derive(Clone)]
struct Clock {
    text: String,
    ms: u64,
}

/// An RFC 3339 time as Unix milliseconds.
fn ms_of(at: &str) -> Option<u64> {
    OffsetDateTime::parse(at, &Rfc3339)
        .map(|at| (at.unix_timestamp_nanos() / 1_000_000).max(0) as u64)
        .ok()
}

impl Clock {
    fn of(event: &RunEvent, floor: u64) -> Self {
        let ms = ms_of(&event.timestamp)
            .unwrap_or(floor)
            // A ledger's clock can step back a little across a restart:
            // time here only goes on.
            .max(floor);
        Self {
            text: event.timestamp.clone(),
            ms,
        }
    }
}

/// Run `run_id`'s timeline from its ledger `events`.
pub fn project_timeline(run_id: &str, events: &[RunEvent]) -> RunTimeline {
    let mut timeline = RunTimeline {
        run_id: run_id.to_owned(),
        ..Default::default()
    };
    let mut open: BTreeMap<String, Open> = BTreeMap::new();
    let mut waits: BTreeMap<String, Clock> = BTreeMap::new();
    let mut block: Option<(Clock, TimelineSpan)> = None;
    let mut floor = 0;
    for event in events {
        let now = Clock::of(event, floor);
        floor = now.ms;
        if timeline.started_at.is_empty() {
            timeline.started_at.clone_from(&now.text);
        }
        let card = event.card_id.as_str();
        match event.kind.as_str() {
            "card_started" if !card.is_empty() && text(event, "card_kind") != "input_card" => {
                if let Some(old) = open.remove(card) {
                    close(&mut timeline, card, old, &now, SpanEnd::Replaced);
                }
                open.insert(
                    card.to_owned(),
                    Open {
                        attempt: event.attempt,
                        from: block.is_none().then(|| now.clone()),
                        sent_again: None,
                        answered: false,
                    },
                );
            }
            "seat_result" if !card.is_empty() => {
                let status = text(event, "status");
                if let Some(work) = open.get_mut(card) {
                    work.answered |= status == "ok";
                }
                timeline.marks.push(TimelineMark {
                    kind: MarkKind::Answered,
                    card_id: card.to_owned(),
                    attempt: event.attempt,
                    at: now.text.clone(),
                    status,
                    detail: String::new(),
                    actor: String::new(),
                });
            }
            "seat_dispatch" if !card.is_empty() => {
                if let Some(work) = open.get_mut(card)
                    && work.answered
                    && work.sent_again.is_none()
                {
                    work.sent_again = Some(TimelineMark {
                        kind: MarkKind::SentAgain,
                        card_id: card.to_owned(),
                        attempt: event.attempt,
                        at: now.text.clone(),
                        status: String::new(),
                        detail: String::new(),
                        actor: String::new(),
                    });
                }
            }
            "card_output" if !card.is_empty() => {
                if let Some(work) = open.remove(card) {
                    let end = if text(event, "status") == "failed" {
                        SpanEnd::Failed
                    } else {
                        SpanEnd::Done
                    };
                    close(&mut timeline, card, work, &now, end);
                }
            }
            "error" | "seat_failed" | "judge_attempt_failed" => {
                let reason = plain_reason(&reason_of(event));
                timeline.marks.push(TimelineMark {
                    kind: MarkKind::Problem,
                    card_id: card.to_owned(),
                    attempt: event.attempt,
                    at: now.text.clone(),
                    status: text(event, "code"),
                    detail: reason,
                    actor: String::new(),
                });
            }
            "gate_verdict" => {
                timeline.marks.push(TimelineMark {
                    kind: MarkKind::Verdict,
                    card_id: event.gate_id.clone(),
                    attempt: event.attempt,
                    at: now.text.clone(),
                    status: text(event, "verdict"),
                    detail: plain_reason(&text(event, "reason")),
                    actor: String::new(),
                });
            }
            "user_input_requested" if !event.gate_id.is_empty() => {
                waits.entry(event.gate_id.clone()).or_insert(now.clone());
            }
            "user_verdict_recorded" if !event.gate_id.is_empty() => {
                if let Some(from) = waits.remove(&event.gate_id) {
                    push(
                        &mut timeline,
                        SpanKind::WaitForUser,
                        &event.gate_id,
                        0,
                        &from,
                        &now,
                        SpanEnd::Done,
                    );
                }
            }
            "run_blocked" => {
                for (card, work) in &mut open {
                    if let Some(from) = work.from.take() {
                        push(
                            &mut timeline,
                            SpanKind::Work,
                            card,
                            work.attempt,
                            &from,
                            &now,
                            SpanEnd::Blocked,
                        );
                    }
                }
                if block.is_none() {
                    let span = TimelineSpan {
                        kind: SpanKind::Blocked,
                        card_id: card.to_owned(),
                        attempt: 0,
                        from: now.text.clone(),
                        until: String::new(),
                        ms: 0,
                        end: SpanEnd::Going,
                        code: text(event, "code"),
                        reason: plain_reason(&reason_of(event)),
                        resumed_by: String::new(),
                        resume_reason: String::new(),
                    };
                    block = Some((now.clone(), span));
                }
            }
            "run_resumed" => {
                if let Some((from, mut span)) = block.take() {
                    span.until.clone_from(&now.text);
                    span.ms = now.ms - from.ms;
                    span.end = SpanEnd::Done;
                    span.resumed_by.clone_from(&event.actor);
                    span.resume_reason = text(event, "reason");
                    timeline.blocked_ms += span.ms;
                    timeline.spans.push(span);
                }
                for work in open.values_mut() {
                    work.from.get_or_insert_with(|| now.clone());
                }
            }
            "run_succeeded" | "run_failed" | "run_picked" | "run_canceled" => {
                let ended = SpanEnd::RunEnded;
                for (card, work) in std::mem::take(&mut open) {
                    close(&mut timeline, &card, work, &now, ended);
                }
                for (gate, from) in std::mem::take(&mut waits) {
                    push(
                        &mut timeline,
                        SpanKind::WaitForUser,
                        &gate,
                        0,
                        &from,
                        &now,
                        ended,
                    );
                }
                if let Some((from, mut span)) = block.take() {
                    span.until.clone_from(&now.text);
                    span.ms = now.ms - from.ms;
                    span.end = ended;
                    timeline.blocked_ms += span.ms;
                    timeline.spans.push(span);
                }
                timeline.marks.push(TimelineMark {
                    kind: MarkKind::Ended,
                    card_id: String::new(),
                    attempt: 0,
                    at: now.text.clone(),
                    status: event.kind.trim_start_matches("run_").to_owned(),
                    detail: plain_reason(&text(event, "reason")),
                    actor: event.actor.clone(),
                });
                timeline.ended_at.clone_from(&now.text);
            }
            _ => {}
        }
    }
    // What still goes on is drawn up to the last event; the reader
    // stretches it to now.
    let last = Clock {
        text: String::new(),
        ms: floor,
    };
    for (card, work) in std::mem::take(&mut open) {
        if let Some(from) = &work.from {
            push(
                &mut timeline,
                SpanKind::Work,
                &card,
                work.attempt,
                from,
                &last,
                SpanEnd::Going,
            );
        }
        timeline.marks.extend(work.sent_again);
    }
    for (gate, from) in waits {
        push(
            &mut timeline,
            SpanKind::WaitForUser,
            &gate,
            0,
            &from,
            &last,
            SpanEnd::Going,
        );
    }
    if let Some((from, mut span)) = block {
        span.ms = last.ms - from.ms;
        timeline.blocked_ms += span.ms;
        timeline.spans.push(span);
    }
    timeline.worked_ms = worked(&timeline);
    timeline.spans.sort_by_key(|span| ms_of(&span.from));
    timeline.marks.sort_by_key(|mark| ms_of(&mark.at));
    timeline
}

/// Ends `work`'s last stretch at `now`, and keeps its second dispatch as a
/// mark unless the output came at once.
fn close(timeline: &mut RunTimeline, card: &str, work: Open, now: &Clock, end: SpanEnd) {
    if let Some(from) = &work.from {
        push(timeline, SpanKind::Work, card, work.attempt, from, now, end);
    }
    if let Some(mark) = work.sent_again {
        let at = ms_of(&mark.at).unwrap_or(now.ms);
        if end != SpanEnd::Done || now.ms.saturating_sub(at) > REATTACH_MS {
            timeline.marks.push(mark);
        }
    }
}

fn push(
    timeline: &mut RunTimeline,
    kind: SpanKind,
    card: &str,
    attempt: i64,
    from: &Clock,
    until: &Clock,
    end: SpanEnd,
) {
    let ms = until.ms.saturating_sub(from.ms);
    if kind == SpanKind::WaitForUser {
        timeline.waited_ms += ms;
    }
    timeline.spans.push(TimelineSpan {
        kind,
        card_id: card.to_owned(),
        attempt,
        from: from.text.clone(),
        until: until.text.clone(),
        ms,
        end,
        code: String::new(),
        reason: String::new(),
        resumed_by: String::new(),
        resume_reason: String::new(),
    });
}

/// How long some step worked: the work spans' union.
fn worked(timeline: &RunTimeline) -> u64 {
    let mut stretches: Vec<(u64, u64)> = timeline
        .spans
        .iter()
        .filter(|span| span.kind == SpanKind::Work)
        .filter_map(|span| {
            let from = ms_of(&span.from)?;
            Some((from, from + span.ms))
        })
        .collect();
    stretches.sort_unstable();
    let mut total = 0;
    let mut reach = 0;
    for (from, until) in stretches {
        let from = from.max(reach);
        if until > from {
            total += until - from;
            reach = until;
        }
    }
    total
}

fn text(event: &RunEvent, name: &str) -> String {
    event
        .data
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// A block's or failure's reason: its detail, else its reason.
fn reason_of(event: &RunEvent) -> String {
    let detail = text(event, "detail");
    if detail.is_empty() {
        text(event, "reason")
    } else {
        detail
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// One ledger event at `ts` (hh:mm:ss on a fixed day).
    fn event(seq: u64, ts: &str, kind: &str, card: &str, attempt: i64, data: Value) -> RunEvent {
        RunEvent {
            timestamp: format!("2026-11-30T{ts}Z"),
            run_id: "run_a".into(),
            seq,
            kind: kind.into(),
            actor: "agent:ahjo".into(),
            card_id: card.into(),
            attempt,
            data: data.as_object().cloned().unwrap_or_default(),
            ..Default::default()
        }
    }

    fn gate(mut e: RunEvent) -> RunEvent {
        e.gate_id = std::mem::take(&mut e.card_id);
        e
    }

    fn by(mut e: RunEvent, actor: &str) -> RunEvent {
        e.actor = actor.into();
        e
    }

    /// Verified Change run_77cd…: the owner worked 22 min, Ahjo shut down
    /// under it and the run stood blocked 2 h 28 min until the user
    /// resumed it; the old "took 2h 50m" hid that.
    #[test]
    fn a_shutdown_under_a_step_is_a_block_and_not_work() {
        let events = [
            event(1, "11:20:40", "run_started", "", 0, json!({})),
            event(
                2,
                "11:20:40",
                "card_started",
                "inp",
                0,
                json!({"card_kind": "input_card"}),
            ),
            event(
                3,
                "11:20:40",
                "card_output",
                "inp",
                0,
                json!({"status": "done"}),
            ),
            event(
                4,
                "11:20:41",
                "card_started",
                "fmn_owner",
                1,
                json!({"card_kind": "step"}),
            ),
            event(5, "11:20:41", "seat_dispatch", "fmn_owner", 1, json!({})),
            event(
                6,
                "11:43:11",
                "run_blocked",
                "",
                0,
                json!({"code": "coordinator_shutdown",
                "reason": "Ahjo shut down while the run was going; resume to continue"}),
            ),
            by(
                event(
                    7,
                    "14:11:01",
                    "run_resumed",
                    "",
                    0,
                    json!({"reason": "Agent finished"}),
                ),
                "user",
            ),
            event(
                8,
                "14:11:02",
                "seat_result",
                "fmn_owner",
                1,
                json!({"status": "ok"}),
            ),
            event(
                9,
                "14:11:02",
                "card_output",
                "fmn_owner",
                1,
                json!({"status": "done"}),
            ),
            gate(event(
                10,
                "14:11:02",
                "gate_verdict",
                "gate_complete",
                1,
                json!({"verdict": "pass", "reason": "check output_contains: found"}),
            )),
            event(
                11,
                "14:11:02",
                "run_succeeded",
                "",
                0,
                json!({"final": true}),
            ),
        ];
        let timeline = project_timeline("run_a", &events);
        assert_eq!(timeline.blocked_ms, (2 * 3600 + 27 * 60 + 50) * 1000);
        assert_eq!(timeline.worked_ms, (22 * 60 + 30 + 1) * 1000);
        let work: Vec<_> = timeline
            .spans
            .iter()
            .filter(|s| s.kind == SpanKind::Work)
            .map(|s| (s.card_id.as_str(), s.attempt, s.end))
            .collect();
        // The input card is no work; the step's attempt is cut by the block.
        assert_eq!(
            work,
            [
                ("fmn_owner", 1, SpanEnd::Blocked),
                ("fmn_owner", 1, SpanEnd::Done)
            ]
        );
        let block = timeline
            .spans
            .iter()
            .find(|s| s.kind == SpanKind::Blocked)
            .unwrap();
        assert_eq!(block.code, "coordinator_shutdown");
        assert_eq!(block.resumed_by, "user");
        assert_eq!(block.end, SpanEnd::Done);
        assert!(block.reason.starts_with("Ahjo shut down"));
        assert_eq!(timeline.ended_at, "2026-11-30T14:11:02Z");
        let kinds: Vec<_> = timeline.marks.iter().map(|m| m.kind).collect();
        assert_eq!(
            kinds,
            [MarkKind::Answered, MarkKind::Verdict, MarkKind::Ended]
        );
        assert_eq!(timeline.marks[1].card_id, "gate_complete");
        assert_eq!(timeline.marks[1].status, "pass");
    }

    /// Design a surface run_bf21…: the place's designer answered and was
    /// sent its brief again in the same second, which the timeline names;
    /// an engine reattaching a seat whose output follows at once is not.
    #[test]
    fn a_brief_sent_again_after_an_answer_is_marked_and_a_reattach_is_not() {
        let events = [
            event(1, "18:37:15", "run_started", "", 0, json!({})),
            event(
                2,
                "18:37:15",
                "card_started",
                "fmn_place",
                1,
                json!({"card_kind": "step"}),
            ),
            event(
                3,
                "18:37:15",
                "card_started",
                "fmn_words",
                1,
                json!({"card_kind": "step"}),
            ),
            event(
                4,
                "18:47:23",
                "seat_result",
                "fmn_place",
                1,
                json!({"status": "ok"}),
            ),
            event(5, "18:47:23", "seat_dispatch", "fmn_place", 1, json!({})),
            event(
                6,
                "18:49:51",
                "seat_result",
                "fmn_words",
                1,
                json!({"status": "ok"}),
            ),
            event(7, "18:49:51", "seat_dispatch", "fmn_words", 1, json!({})),
            event(
                8,
                "18:49:52",
                "card_output",
                "fmn_words",
                1,
                json!({"status": "done"}),
            ),
            event(
                9,
                "18:50:43",
                "error",
                "fmn_place",
                0,
                json!({"code": "seat_stuck",
                "detail": "seat_stuck: the agent was sent its brief (executor_error)"}),
            ),
            event(
                10,
                "18:50:43",
                "run_blocked",
                "fmn_place",
                0,
                json!({"code": "seat_stuck"}),
            ),
            by(
                event(11, "18:50:55", "run_resumed", "", 0, json!({})),
                "agent:ahjo",
            ),
            event(
                12,
                "18:55:29",
                "card_started",
                "fmn_place",
                2,
                json!({"card_kind": "step"}),
            ),
            by(
                event(
                    13,
                    "18:59:05",
                    "run_canceled",
                    "",
                    0,
                    json!({"reason": "stuck three times", "final": true}),
                ),
                "agent:ahjo",
            ),
        ];
        let timeline = project_timeline("run_a", &events);
        let again: Vec<_> = timeline
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::SentAgain)
            .map(|m| (m.card_id.as_str(), m.at.as_str()))
            .collect();
        assert_eq!(again, [("fmn_place", "2026-11-30T18:47:23Z")]);
        let problem = timeline
            .marks
            .iter()
            .find(|m| m.kind == MarkKind::Problem)
            .unwrap();
        assert_eq!(problem.detail, "The agent was sent its brief");
        // Attempt 1 is replaced by attempt 2, which the stop ends.
        let place: Vec<_> = timeline
            .spans
            .iter()
            .filter(|s| s.card_id == "fmn_place" && s.kind == SpanKind::Work)
            .map(|s| (s.attempt, s.end))
            .collect();
        assert_eq!(
            place,
            [
                (1, SpanEnd::Blocked),
                (1, SpanEnd::Replaced),
                (2, SpanEnd::RunEnded)
            ]
        );
        let ended = timeline.marks.last().unwrap();
        assert_eq!(
            (ended.kind, ended.status.as_str(), ended.actor.as_str()),
            (MarkKind::Ended, "canceled", "agent:ahjo")
        );
    }

    #[test]
    fn a_user_gate_waits_until_answered_and_a_going_run_is_left_open() {
        let events = [
            event(1, "10:00:00", "run_started", "", 0, json!({})),
            event(
                2,
                "10:00:00",
                "card_started",
                "fmn_a",
                1,
                json!({"card_kind": "step"}),
            ),
            event(
                3,
                "10:05:00",
                "card_output",
                "fmn_a",
                1,
                json!({"status": "done"}),
            ),
            gate(event(
                4,
                "10:05:00",
                "user_input_requested",
                "gate_u",
                0,
                json!({}),
            )),
            gate(event(
                5,
                "10:25:00",
                "user_verdict_recorded",
                "gate_u",
                0,
                json!({}),
            )),
            event(
                6,
                "10:25:01",
                "card_started",
                "fmn_b",
                1,
                json!({"card_kind": "step"}),
            ),
            event(7, "10:26:01", "seat_dispatch", "fmn_b", 1, json!({})),
        ];
        let timeline = project_timeline("run_a", &events);
        assert_eq!(timeline.waited_ms, 20 * 60 * 1000);
        assert!(timeline.ended_at.is_empty());
        let going = timeline.spans.last().unwrap();
        assert_eq!(
            (
                going.card_id.as_str(),
                going.end,
                going.until.as_str(),
                going.ms
            ),
            ("fmn_b", SpanEnd::Going, "", 60_000)
        );
    }
}
