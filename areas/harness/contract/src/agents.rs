//! Commands shared by the CLI, MCP and app for saved agents: agent setups
//! kept for reuse, each with its track record.

use ahjo_core::TypedCommand;
use ahjo_relay_model::{
    Agent, AgentUsage, Effort, EffortPolicy, Harness, HarnessChoices, TrackRecordEntry,
    UnreadableAgent,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// List saved agents, the current reasoning effort policy, and supported efforts.
///
/// Consult `effort_policy` before choosing an effort for a harness and model.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListAgents {}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListedAgents {
    pub node: String,
    pub agents: Vec<Agent>,
    pub unreadable: Vec<UnreadableAgent>,
    pub harnesses: Vec<HarnessChoices>,
    pub effort_policy: Vec<EffortPolicy>,
}

/// Show a saved agent, its track record and the relays where it is used.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowAgent {
    /// The saved agent's id.
    pub agent: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ShownAgent {
    pub node: String,
    pub agent: Agent,
    pub etag: String,
    pub usage: AgentUsage,
}

/// Create a saved agent with its instructions and harness settings.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAgent {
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
pub struct EditAgent {
    /// The saved agent's id.
    pub agent: String,
    /// A version from agent show. Omit to use the current version.
    pub etag: Option<String>,
    pub name: Option<String>,
    pub instructions: Option<String>,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    /// Replaces the whole track record: each entry is {"at","by","text"}, one
    /// `--track-record` per entry. Read it with agent show and pass it back with yours added.
    pub track_record: Option<Vec<TrackRecordEntry>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EditedAgent {
    pub node: String,
    pub agent: Agent,
    pub etag: String,
}

/// Archive a saved agent. Its file can be moved back to restore it.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteAgent {
    /// The saved agent's id.
    pub agent: String,
    /// A version from agent show. Omit to use the current version.
    pub etag: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeletedAgent {
    pub node: String,
    pub agent: String,
}

impl TypedCommand for ListAgents {
    const NAME: &'static str = "agent_list";
    type Output = ListedAgents;
}
impl TypedCommand for ShowAgent {
    const NAME: &'static str = "agent_show";
    type Output = ShownAgent;
}
impl TypedCommand for CreateAgent {
    const NAME: &'static str = "agent_create";
    type Output = EditedAgent;
}
impl TypedCommand for EditAgent {
    const NAME: &'static str = "agent_edit";
    type Output = EditedAgent;
}
impl TypedCommand for DeleteAgent {
    const NAME: &'static str = "agent_delete";
    type Output = DeletedAgent;
}
