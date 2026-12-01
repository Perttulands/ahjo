//! Step types, their seat shapes, and seat ids.

use super::possessive;
use ahjo_relay_model::{
    COMMAND_TIMEOUT_DEFAULT, COMMAND_TIMEOUT_MAX, Code, Finding, Formation, PortKind, Relay, Step,
};

/// What a seat id may be, for messages: its seat's session is named after
/// it, and a relayed verdict names it.
const SEAT_ID_RULE: &str =
    "a letter or digit, then up to 63 letters, digits, underscores or hyphens";

pub fn valid_seat_id(id: &str) -> bool {
    let mut chars = id.chars();
    id.len() <= 64
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether `node` names a node and its environment, `<node>/<environment>`.
pub fn valid_node(node: &str) -> bool {
    node.split_once('/').is_some_and(|(name, environment)| {
        !name.is_empty()
            && !name.contains(char::is_whitespace)
            && ["linux", "wsl", "windows"].contains(&environment)
    })
}

/// A step's node names the node and its environment.
pub fn node_findings(relay: &Relay) -> Vec<Finding> {
    relay
        .steps
        .iter()
        .filter(|step| !step.node.is_empty() && !valid_node(&step.node))
        .map(|step| {
            Finding::new(
                Code::UnknownNode,
                &step.id,
                format!(
                    "step {:?} runs on {:?}; name it as <node>/<linux|wsl|windows>, or clear it to run on the coordinator",
                    step.id, step.node
                ),
            )
        })
        .collect()
}

pub fn shape_findings(relay: &Relay) -> Vec<Finding> {
    let mut findings = Vec::new();
    for step in &relay.steps {
        if step.is_command() || step.timeout_seconds.is_some() {
            findings.extend(command_findings(relay, step));
            continue;
        }
        if step.formation == Formation::Peer {
            findings.push(Finding::new(
                Code::UnsupportedStep,
                &step.id,
                format!(
                    "peer step {:?} is not supported; use solo or orchestrated",
                    step.id
                ),
            ));
        }
        if step.formation == Formation::Unset {
            findings.push(Finding::new(
                Code::InvalidStepFormation,
                &step.id,
                format!("step {:?} needs a formation", step.id),
            ));
        } else {
            findings.extend(seat_shape_finding(step));
        }
    }
    findings
}

/// A command step runs one command line with no seat, on the coordinator,
/// within its timeout, and gives every output port the same text. The
/// relay's inputs reach the command as environment variables: an input's
/// `{name}` in it would reach the shell as it is written, so it is refused.
fn command_findings(relay: &Relay, step: &Step) -> Vec<Finding> {
    let name = relay.card_name(&step.id);
    let mut problems = Vec::new();
    if !step.is_command() {
        problems.push(format!(
            "step {name:?} sets timeout_seconds but runs no command; give it a command, or remove timeout_seconds"
        ));
    }
    if step.command.contains('\0') {
        problems.push(format!("{} command holds a NUL byte", possessive(name)));
    }
    if !step.formation.is_unset() || !step.seats.is_empty() {
        problems.push(format!(
            "command step {name:?} runs its command with no seats; remove its formation and seats, or its command"
        ));
    }
    if step.brief.is_some() {
        problems.push(format!(
            "command step {name:?} has a brief, which no agent reads; remove the brief, or the command"
        ));
    }
    if !step.node.is_empty() {
        problems.push(format!(
            "command step {name:?} runs on the coordinator's node; clear its node"
        ));
    }
    let timeout = step.command_timeout();
    if !(1..=COMMAND_TIMEOUT_MAX).contains(&timeout) {
        problems.push(format!(
            "{} timeout_seconds is {timeout}; give 1 to {COMMAND_TIMEOUT_MAX} seconds, or remove it for {COMMAND_TIMEOUT_DEFAULT}",
            possessive(name)
        ));
    }
    for port in step
        .outputs
        .iter()
        .filter(|port| port.kind() != PortKind::Text)
    {
        problems.push(format!(
            "{} output {:?} is a {}; a command step's outputs are text",
            possessive(name),
            port.name(),
            port.kind()
        ));
    }
    let inputs = super::inputs::run_input_names(relay);
    let mut seen = Vec::new();
    for reference in super::inputs::references(&step.command) {
        // Only an input's own name: `awk '{print}'` is no reference.
        let input = inputs.contains(&reference) || reference == crate::run_inputs::ISSUE_REFERENCE;
        if !input || seen.contains(&reference) {
            continue;
        }
        seen.push(reference);
        problems.push(format!(
            "{} command names {{{reference}}}, which the shell reads as it is; a command gets the relay's inputs as environment variables, so write \"${reference}\"",
            possessive(name)
        ));
    }
    problems
        .into_iter()
        .map(|message| Finding::new(Code::InvalidCommand, &step.id, message))
        .collect()
}

/// Solo has one seat; peer has two or more and no lead; orchestrated
/// has one lead and a worker beside it.
fn seat_shape_finding(step: &Step) -> Option<Finding> {
    let id = &step.id;
    let problem = |code, message| Some(Finding::new(code, id, message));
    let seats = step.seats.len();
    if seats == 0 {
        return problem(
            Code::StepWithoutSeats,
            format!("step {id:?} has no seats; add a seat and staff it"),
        );
    }
    let leads = step.seats.iter().filter(|seat| seat.lead).count();
    match step.formation {
        Formation::Solo if seats != 1 => problem(
            Code::InvalidStepShape,
            format!("solo step {id:?} needs exactly one seat; it has {seats}"),
        ),
        Formation::Peer if seats < 2 || leads != 0 => problem(
            Code::InvalidStepShape,
            format!(
                "peer step {id:?} needs at least two seats and no leads; it has {seats} seats and {leads} leads"
            ),
        ),
        Formation::Orchestrated if leads != 1 => problem(
            Code::OrchestratedLead,
            format!("orchestrated step {id:?} needs exactly one lead seat; it has {leads}"),
        ),
        Formation::Orchestrated if seats < 2 => problem(
            Code::OrchestratedLead,
            format!("orchestrated step {id:?} needs a worker seat beside its lead"),
        ),
        _ => None,
    }
}

/// A seat id used by more than one seat, and one that breaks the seat id
/// rule. Two seats with one id would share a session name, and a verdict
/// relayed by that seat would name neither.
pub fn seat_id_findings(relay: &Relay) -> Vec<Finding> {
    let mut holders: Vec<(&str, Vec<&str>)> = Vec::new();
    for step in &relay.steps {
        for seat in relay_seats(step) {
            match holders.iter_mut().find(|(id, _)| *id == seat) {
                Some((_, steps)) => steps.push(&step.id),
                None => holders.push((seat, vec![&step.id])),
            }
        }
    }
    let mut findings = Vec::new();
    for (seat, steps) in holders.iter().filter(|(_, steps)| steps.len() > 1) {
        let mut cards: Vec<&str> = Vec::new();
        for card in steps {
            if !cards.contains(card) {
                cards.push(card);
            }
        }
        let described = match cards.as_slice() {
            [only] => format!("{} seats of step {only:?}", steps.len()),
            _ => {
                let quoted: Vec<_> = cards.iter().map(|card| format!("{card:?}")).collect();
                format!("steps {}", quoted.join(" and "))
            }
        };
        for card in &cards {
            findings.push(Finding::new(
                Code::DuplicateSeatId,
                card,
                format!("seat id {seat:?} is used by {described}; give every seat in the relay its own id"),
            ));
        }
    }
    for step in &relay.steps {
        for seat in relay_seats(step).filter(|seat| !valid_seat_id(seat)) {
            findings.push(Finding::new(
                Code::InvalidSeatId,
                &step.id,
                format!(
                    "{} seat id {seat:?} is not a seat id Ahjo can use: {SEAT_ID_RULE}; rename it in the relay file",
                    possessive(relay.card_name(&step.id))
                ),
            ));
        }
    }
    findings
}

/// A step's non-blank seat ids.
fn relay_seats(step: &Step) -> impl Iterator<Item = &str> {
    step.seats
        .iter()
        .map(|seat| seat.id.as_str())
        .filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::valid_seat_id;

    #[test]
    fn seat_ids_follow_the_rule() {
        assert!(valid_seat_id("w1"));
        assert!(valid_seat_id(&format!("a{}", "b".repeat(63))));
        assert!(!valid_seat_id(&format!("a{}", "b".repeat(64))));
        assert!(!valid_seat_id("_w"));
        assert!(!valid_seat_id("worker one"));
        assert!(!valid_seat_id("työ"));
    }
}
