//! A saved agent, its track record and where relays use it.
use crate::{Effort, Harness};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Schema 2 renamed `notes` to `track_record`; the upgrade rewrites older files.
pub const AGENT_SCHEMA: i64 = 2;

/// A saved agent: an agent setup kept for reuse.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Agent {
    pub schema: i64,
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub harness: Harness,
    pub model: String,
    pub effort: Effort,
    /// How the saved agent has done, in plain words, newest last.
    pub track_record: Vec<TrackRecordEntry>,
}

/// One entry in a saved agent's track record: when, who wrote it, and what.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TrackRecordEntry {
    pub at: String,
    pub by: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AgentUse {
    pub relay_id: String,
    pub relay_slug: String,
    pub relay_title: String,
    pub step_id: String,
    pub step_title: String,
    pub seat_id: String,
    pub seat_label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UnreadableAgent {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AgentUsage {
    pub usage: Vec<AgentUse>,
    pub complete: bool,
    pub unreadable: Vec<UnreadableAgent>,
}
