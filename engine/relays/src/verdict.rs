//! Atomic decisions on pending user gate requests.
use crate::{Coordinator, RunEvent, run_storage::now};
use ahjo_relay_model::{RunProjection, UserVerdict};
use serde_json::json;
use std::io;

impl Coordinator {
    pub fn record_verdict(
        &self,
        run: &str,
        gate: &str,
        request: UserVerdict,
    ) -> Result<RunProjection, crate::Error> {
        (|| -> io::Result<RunProjection> {
        if request.requested_seq == 0
            || !["pass", "fail"].contains(&request.verdict.as_str())
            || !answering_seat_id(&request.seat_id)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "requested_seq, pass or fail verdict and a seat id of letters, digits, _ and - required",
            ));
        }
        let control = self.inner.controls.lock().unwrap().get(run).cloned();
        let guard = control.as_ref().map(|control| control.done.lock().unwrap());
        if control
            .as_ref()
            .is_some_and(|control| control.canceled.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "run is final or aborting",
            ));
        }
        let actor = if request.actor.is_empty() { crate::DEFAULT_ACTOR } else { &request.actor };
        let event = RunEvent {
            kind: "user_verdict_recorded".into(),
            gate_id: gate.into(),
            card_id: gate.into(),
            timestamp: now(),
            actor: actor.into(),
            data: json!({"requested_seq":request.requested_seq,"verdict":request.verdict,"reason":request.reason,"decided_by":actor,"seat_id":request.seat_id}).as_object().unwrap().clone(),
            ..Default::default()
        };
        let appended = self.ledger(run)?.append_checked(event, |events| {
            crate::gate_replay::validate(events)?;
            crate::user_replay::validate(events)?;
            crate::code_binding::validate_run(self, run, events)?;
            let projection = crate::project_run(events, run).map_err(crate::error::to_io)?;
            if projection.r#final
                || !projection.waiting_gates.iter().any(|pending| {
                    pending.gate_id == gate && pending.requested_seq == request.requested_seq
                })
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "user gate request is no longer pending",
                ));
            }
            if events.iter().any(|event| {
                event.seq == request.requested_seq && crate::run_pick::is_pick(event)
            }) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "this gate waits for the user to pick the best attempt, not for a verdict: answer it with ahjo run pick",
                ));
            }
            Ok(())
        })?;
        drop(guard);
        self.changed(run, appended.seq);
        if let Some(control) = self.inner.controls.lock().unwrap().get(run)
            && let Some(wake) = control.wake.lock().unwrap().as_ref()
        {
            let _ = wake.send(());
        }
        self.run(run).map_err(crate::error::to_io)
     })().map_err(crate::error::io)
    }
}

/// Whether an answer's seat id is empty (the user answered) or names a
/// seat: at most 64 letters, digits, `_` and `-`, starting with a letter
/// or digit.
pub(crate) fn answering_seat_id(seat_id: &str) -> bool {
    let seat = seat_id.as_bytes();
    seat.is_empty()
        || (seat.len() <= 64
            && seat[0].is_ascii_alphanumeric()
            && seat
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-'))
}
