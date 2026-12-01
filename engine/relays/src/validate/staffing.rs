//! Staffing: every seat states a harness and effort a seat can start with,
//! and any agent it names is available.

use crate::SavedAgentStore;
use crate::harness::Harnesses;
use ahjo_relay_model::{Code, Finding, Relay};

pub fn findings(relay: &Relay, agents: &SavedAgentStore, harnesses: &Harnesses) -> Vec<Finding> {
    let mut findings = Vec::new();
    for step in &relay.steps {
        let id = &step.id;
        let mut add = |code, message| findings.push(Finding::new(code, id, message));
        for seat in &step.seats {
            let name = seat.name();
            if !seat.staffed() {
                add(
                    Code::UnstaffedSeat,
                    format!(
                        "step {id:?} seat {name} needs a harness and effort, and optionally a saved agent"
                    ),
                );
                continue;
            }
            let agent = if seat.agent.is_empty() {
                None
            } else {
                match agents.read(&seat.agent) {
                    Ok(agent) => Some(agent),
                    Err(error) => {
                        let agent = &seat.agent;
                        let (code, message) = if error.code == "not_found" {
                            if agents
                                .dir()
                                .join("archive")
                                .join(format!("{agent}.toml"))
                                .is_file()
                            {
                                (
                                    Code::ArchivedSavedAgent,
                                    format!(
                                        "uses archived saved agent {agent:?}; restaff it or restore its file from agents/archive"
                                    ),
                                )
                            } else {
                                (
                                    Code::UnavailableSavedAgent,
                                    format!("names unknown saved agent {agent:?}"),
                                )
                            }
                        } else {
                            (
                                Code::UnavailableSavedAgent,
                                format!("cannot read saved agent {agent:?}: {error}"),
                            )
                        };
                        add(code, format!("step {id:?} seat {name} {message}"));
                        // A missing definition only prevents checking settings it would supply.
                        if seat.harness.is_unset() || seat.effort.is_unset() {
                            continue;
                        }
                        None
                    }
                }
            };
            let settings = seat.settings(agent.as_ref());
            let subject = format!("seat {name}");
            if let Err(problem) = harnesses.check(
                &subject,
                settings.harness.as_str(),
                &settings.model,
                settings.effort.as_str(),
            ) {
                add(
                    Code::InvalidSeatSettings,
                    format!("step {id:?} {}", problem.message),
                );
            }
        }
    }
    findings
}
