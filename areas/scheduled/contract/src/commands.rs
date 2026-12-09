//! Request and response types for the scheduled commands.

use ahjo_core::NodeId;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Schedule, ScheduledPrompt, SendEntry};

/// List the scheduled prompts and when they send.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledList {
    /// Each prompt in full, as `scheduled show` gives it, instead of its summary.
    pub full: Option<bool>,
}

/// Show a scheduled prompt in full, with its recent sends and audit.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledShow {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
}

/// Schedule a prompt into sessions, every N minutes, on a cron or once.
///
/// Example: ahjo scheduled create nudge 'Check the build' ops build --every 60
/// Example: ahjo scheduled create review 'Review the night' ops --at 2026-12-04T09:00 --timezone Europe/Helsinki
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledCreate {
    /// The name of the scheduled prompt.
    pub name: String,
    /// Pasted into each session, then Enter.
    pub prompt: String,
    /// Session names, user/name for another Unix user's. On the command line, give each after the prompt.
    pub sessions: Vec<String>,
    /// Fire every this many minutes.
    #[schemars(range(min = 1))]
    pub every: Option<i64>,
    /// Five cron fields, instead of every.
    pub cron: Option<String>,
    /// Send once, at this time instead of every or cron: 2026-12-04T09:00 in the timezone, or an instant with its offset.
    pub at: Option<String>,
    /// IANA zone for cron and at. Defaults to the node's zone.
    pub timezone: Option<String>,
    /// Start paused. Defaults to false.
    pub paused: Option<bool>,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
    /// The issue (a Bead) the prompt is about, named last in the line Ahjo puts first in a prompt an agent schedules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

/// Change the given fields of a scheduled prompt.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledEdit {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
    /// The new name of the scheduled prompt.
    pub name: Option<String>,
    /// Pasted into each session, then Enter.
    pub prompt: Option<String>,
    /// Replacement session names, user/name for another Unix user's. Repeat --sessions for each.
    pub sessions: Option<Vec<String>>,
    /// Fire every this many minutes.
    #[schemars(range(min = 1))]
    pub every: Option<i64>,
    /// Five cron fields, instead of every.
    pub cron: Option<String>,
    /// Send once, at this time instead of every or cron: 2026-12-04T09:00 in the timezone, or an instant with its offset.
    pub at: Option<String>,
    /// IANA zone for cron and at. Defaults to the node's zone.
    pub timezone: Option<String>,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
}

/// Duplicate a scheduled prompt and start the copy paused.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledCopy {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
    /// The copy's name. Defaults to the original name with (copy) appended.
    pub name: Option<String>,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
}

/// Pause a scheduled prompt.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledPause {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
}

/// Resume a paused or held scheduled prompt.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledResume {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
}

/// Send a scheduled prompt now, whatever its schedule.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledSend {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
    /// Who the prompt's audit names for this change: user, or agent:<name>. Defaults to agent:ahjo.
    pub by: Option<String>,
}

/// Delete a scheduled prompt.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduledDelete {
    /// The scheduled prompt’s id, or its name if unique.
    pub id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduledListed {
    #[schemars(with = "String")]
    pub node: NodeId,
    pub scheduled_prompts: Vec<ListedPrompt>,
}

/// A listed prompt: its summary, or the prompt in full with `full`.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ListedPrompt {
    Full(Box<ScheduledPrompt>),
    Summary(Box<ScheduledSummary>),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduledSummary {
    pub id: String,
    pub name: String,
    pub sessions: Vec<String>,
    pub schedule: Schedule,
    pub paused: bool,
    /// Why the node is holding the prompt, or an empty string.
    pub held: String,
    /// When its next send goes: at the time it was moved to where that
    /// send is changed, and the one after where it is skipped.
    pub next_send: Option<Timestamp>,
    pub last_status: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduledPromptResult {
    #[schemars(with = "String")]
    pub node: NodeId,
    pub scheduled_prompt: ScheduledPrompt,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduledSent {
    pub scheduled_prompt: ScheduledPrompt,
    pub send: SendEntry,
    #[schemars(with = "String")]
    pub node: NodeId,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ScheduledDeleted {
    pub deleted: String,
    #[schemars(with = "String")]
    pub node: NodeId,
}

ahjo_core::typed_commands! {
    names NAMES;
    ScheduledList => "scheduled_list", ScheduledListed;
    ScheduledShow => "scheduled_show", ScheduledPromptResult;
    ScheduledCreate => "scheduled_create", ScheduledPromptResult;
    ScheduledEdit => "scheduled_edit", ScheduledPromptResult;
    ScheduledCopy => "scheduled_copy", ScheduledPromptResult;
    ScheduledPause => "scheduled_pause", ScheduledPromptResult;
    ScheduledResume => "scheduled_resume", ScheduledPromptResult;
    ScheduledSend => "scheduled_send", ScheduledSent;
    ScheduledDelete => "scheduled_delete", ScheduledDeleted;
}
