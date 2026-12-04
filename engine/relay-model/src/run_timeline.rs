//! A run in time, as its ledger tells it: when each step worked, when a
//! gate waited for the user, when the run stood blocked until a resume,
//! and the moments between (a verdict, an agent's answer, a stop).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct RunTimeline {
    pub run_id: String,
    /// RFC 3339, as every time here.
    pub started_at: String,
    /// When the run ended, or empty while it goes on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ended_at: String,
    /// How long some step was working, overlaps counted once.
    pub worked_ms: u64,
    /// How long the run stood blocked, waiting for a resume.
    pub blocked_ms: u64,
    /// How long a gate waited for the user to decide.
    pub waited_ms: u64,
    /// In the order they began.
    pub spans: Vec<TimelineSpan>,
    /// In the order they happened.
    pub marks: Vec<TimelineMark>,
}

/// Something that lasted. A step's attempt is one span from its start to
/// its output, or several when the run blocked in between.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct TimelineSpan {
    pub kind: SpanKind,
    /// The step that worked, the gate that waited, or the step a block
    /// stopped at; empty for a block of the whole run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub card_id: String,
    /// The step's attempt; 0 for a block.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attempt: i64,
    pub from: String,
    /// Empty while it goes on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub until: String,
    pub ms: u64,
    pub end: SpanEnd,
    /// A block's code (`coordinator_shutdown`, `seat_stuck`), else empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Why, in plain words: a block's reason, or a failed attempt's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// Who resumed a block (`user`, `ahjo:restart`, `agent:<name>`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resumed_by: String,
    /// The words they resumed it with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resume_reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    /// A step working on an attempt.
    Work,
    /// A gate waiting for the user to decide or pick.
    WaitForUser,
    /// The run blocked until a resume.
    Blocked,
}

/// How a span ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpanEnd {
    /// It goes on.
    Going,
    /// The attempt gave its output, the gate was answered, the block resumed.
    Done,
    /// The attempt failed.
    Failed,
    /// The run blocked while the attempt worked; it goes on in a later span.
    Blocked,
    /// The step started another attempt before this one gave its output.
    Replaced,
    /// The run ended first: stopped, failed or finished elsewhere.
    RunEnded,
}

/// A moment.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct TimelineMark {
    pub kind: MarkKind,
    /// The step or gate it happened at; empty for the run itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub card_id: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attempt: i64,
    pub at: String,
    /// A verdict's `pass` or `fail`, an agent's answer status (`ok`,
    /// `abandoned`), or how the run ended (`succeeded`, `failed`,
    /// `canceled`, `picked`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// In plain words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Who acted, where it matters: who stopped the run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub actor: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    /// A seat's agent said it was done.
    Answered,
    /// A seat that had answered was sent its brief again.
    SentAgain,
    /// Something went wrong at a step: the reason a block follows.
    Problem,
    /// A gate's verdict on an attempt.
    Verdict,
    /// The run ended.
    Ended,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}
