//! Commands shared by the CLI, MCP and app for saved agents: agent setups
//! kept for reuse, each with its track record.

use ahjo_core::TypedCommand;
use ahjo_relay_model::{
    Effort, EffortPolicy, Harness, HarnessChoices, SavedAgent, SavedAgentUsage, TrackRecordEntry,
    UnreadableSavedAgent,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// List saved agents, the current reasoning effort policy, and supported efforts.
///
/// Consult `effort_policy` before choosing an effort for a harness and model.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListSavedAgents {}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListedSavedAgents {
    pub node: String,
    pub agents: Vec<SavedAgent>,
    pub unreadable: Vec<UnreadableSavedAgent>,
    pub harnesses: Vec<HarnessChoices>,
    pub effort_policy: Vec<EffortPolicy>,
}

/// Show a saved agent, its track record and the relays where it is used.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowSavedAgent {
    /// The saved agent's id.
    pub agent: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ShownSavedAgent {
    pub node: String,
    pub agent: SavedAgent,
    pub etag: String,
    pub usage: SavedAgentUsage,
}

/// Create a saved agent with its instructions and harness settings.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSavedAgent {
    /// The saved agent's id.
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub harness: Harness,
    /// An empty model uses the harness default.
    #[serde(default)]
    pub model: String,
    pub effort: Effort,
}

/// Change a saved agent's fields or track record. Omitted fields keep their values.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditSavedAgent {
    /// The saved agent's id.
    pub agent: String,
    /// A version from agent show. Omit to use the current version.
    pub etag: Option<String>,
    pub name: Option<String>,
    pub instructions: Option<String>,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    /// Replaces the whole track record, to correct or prune it; to add an entry
    /// use agent record. Each entry is {"at","by","text"}, one `--track-record`
    /// per entry; the ones you leave out are gone.
    pub track_record: Option<Vec<TrackRecordEntry>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EditedSavedAgent {
    pub node: String,
    pub agent: SavedAgent,
    pub etag: String,
}

/// Add one entry to a saved agent's track record: how it did, in plain words.
/// The time is filled in, and the rest of the record stays.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordSavedAgent {
    /// The saved agent's id.
    pub agent: String,
    /// How it did: what went well or badly, and on what.
    pub text: String,
    /// Your name, e.g. claude-7 (agent:claude-7). Omitted, it is agent:ahjo.
    pub by: Option<String>,
}

/// Archive a saved agent. Its file can be moved back to restore it.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSavedAgent {
    /// The saved agent's id.
    pub agent: String,
    /// A version from agent show. Omit to use the current version.
    pub etag: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeletedSavedAgent {
    pub node: String,
    pub agent: String,
}

impl TypedCommand for ListSavedAgents {
    const NAME: &'static str = "agent_list";
    type Output = ListedSavedAgents;
}
impl TypedCommand for ShowSavedAgent {
    const NAME: &'static str = "agent_show";
    type Output = ShownSavedAgent;
}
impl TypedCommand for CreateSavedAgent {
    const NAME: &'static str = "agent_create";
    type Output = EditedSavedAgent;
}
impl TypedCommand for EditSavedAgent {
    const NAME: &'static str = "agent_edit";
    type Output = EditedSavedAgent;
}
impl TypedCommand for RecordSavedAgent {
    const NAME: &'static str = "agent_record";
    type Output = EditedSavedAgent;
}
impl TypedCommand for DeleteSavedAgent {
    const NAME: &'static str = "agent_delete";
    type Output = DeletedSavedAgent;
}
