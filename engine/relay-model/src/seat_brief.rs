//! A seat's brief as sent, told apart into its parts: Ahjo's own frame
//! around it (the run, the seat, its folders, how to answer), the step's
//! goal as the relay wrote it, the saved agent's instructions and the
//! input routed to it. The brief is written by the relay engine's
//! `seats::brief`; its tests hold this reading to what it writes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which part of a brief a stretch of it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// What Ahjo writes around every brief.
    Frame,
    /// The step's goal and references, as the relay gives them.
    Goal,
    /// The saved agent's instructions.
    Instructions,
    /// The input and gate feedback routed to the step.
    Inputs,
}

/// One stretch of a brief, its lines whole and with their line ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BriefPart {
    pub part: Part,
    pub text: String,
}

/// The line that opens the goal.
const GOAL: &str = "Goal:";
/// The line that opens the saved agent's instructions.
const INSTRUCTIONS: &str = "Agent instructions:";
/// The line that opens the routed input.
const INPUTS: &str = "Routed input and feedback:";
/// How the lines Ahjo writes after the input begin.
const FRAME_AFTER: [&str; 6] = [
    "Return all and only these output ports",
    "Return exactly one fenced `ahjo-verdict`",
    "judge recommend contract:",
    "judge pick contract:",
    "When finished, end your",
    "You are a worker on this team.",
];

/// The brief in its parts, in order; their texts joined are the brief.
pub fn brief_parts(brief: &str) -> Vec<BriefPart> {
    let mut parts: Vec<BriefPart> = Vec::new();
    let mut part = Part::Frame;
    for line in brief.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        part = match part {
            _ if bare == GOAL => Part::Goal,
            _ if bare == INSTRUCTIONS => Part::Instructions,
            _ if bare == INPUTS => Part::Inputs,
            Part::Goal | Part::Instructions if bare.starts_with("Context path: ") => Part::Frame,
            Part::Inputs | Part::Goal | Part::Instructions
                if FRAME_AFTER.iter().any(|start| bare.starts_with(start)) =>
            {
                Part::Frame
            }
            other => other,
        };
        match parts.last_mut() {
            Some(last) if last.part == part => last.text.push_str(line),
            _ => parts.push(BriefPart {
                part,
                text: line.to_owned(),
            }),
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(brief: &str) -> Vec<(Part, &str)> {
        let parts = brief_parts(brief);
        assert_eq!(
            parts.iter().map(|p| p.text.as_str()).collect::<String>(),
            brief
        );
        let mut at = 0;
        parts
            .iter()
            .map(|p| {
                let text = &brief[at..at + p.text.len()];
                at += p.text.len();
                (p.part, text)
            })
            .collect()
    }

    /// Ahjo's lines before the goal and after the input are its frame,
    /// whatever lies between them.
    #[test]
    fn the_frame_surrounds_the_goal_and_the_input() {
        let brief = "Run: r\nStep: S (s)\n\nGoal:\nDo {x}.\n\nKeep going.\n\nAgent instructions:\nBe brief.\nContext path: /c\n\nRouted input and feedback:\nx: 1\n\nReturn all and only these output ports in one block.\n- out (text)\n\nWhen finished, end your last message with this line\n";
        assert_eq!(
            parts(brief),
            [
                (Part::Frame, "Run: r\nStep: S (s)\n\n"),
                (Part::Goal, "Goal:\nDo {x}.\n\nKeep going.\n\n"),
                (Part::Instructions, "Agent instructions:\nBe brief.\n"),
                (Part::Frame, "Context path: /c\n\n"),
                (Part::Inputs, "Routed input and feedback:\nx: 1\n\n"),
                (
                    Part::Frame,
                    "Return all and only these output ports in one block.\n- out (text)\n\nWhen finished, end your last message with this line\n"
                ),
            ]
        );
    }

    /// A brief with no goal is frame up to its input.
    #[test]
    fn a_brief_without_a_goal_is_frame_and_input() {
        assert_eq!(
            parts("Run: r\n\nRouted input and feedback:\nhi\n"),
            [
                (Part::Frame, "Run: r\n\n"),
                (Part::Inputs, "Routed input and feedback:\nhi\n"),
            ]
        );
    }
}
