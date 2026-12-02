//! Commands shared by the CLI, MCP and app for saved agents: agent setups
//! kept for reuse, each with its track record.

use ahjo_relay_model::{
    Effort, EffortPolicy, Harness, HarnessChoices, SavedAgentUsage, TrackRecordEntry,
    UnreadableSavedAgent,
};
/// A saved agent as it is stored, and who acted, as the relays write them.
pub use ahjo_relay_model::{SAVED_AGENT_SCHEMA, SavedAgent, actor_from};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// List saved agents, the node's harnesses with their model ids and efforts, and the reasoning effort policy.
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

ahjo_core::typed_commands! {
    names NAMES;
    ListSavedAgents => "agent_list", ListedSavedAgents;
    ShowSavedAgent => "agent_show", ShownSavedAgent;
    CreateSavedAgent => "agent_create", EditedSavedAgent;
    EditSavedAgent => "agent_edit", EditedSavedAgent;
    RecordSavedAgent => "agent_record", EditedSavedAgent;
    DeleteSavedAgent => "agent_delete", DeletedSavedAgent;
}
