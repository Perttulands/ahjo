//! A saved agent, its track record and where relays use it.
use crate::{Effort, Harness};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Schema 2 renamed `notes` to `track_record`; schema 3 names the user `user`
/// in it. The upgrade rewrites older files.
pub const SAVED_AGENT_SCHEMA: i64 = 3;

/// A saved agent: an agent setup kept for reuse.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SavedAgent {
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
    /// `user` or `agent:<name>`.
    pub by: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SavedAgentUse {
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
pub struct UnreadableSavedAgent {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SavedAgentUsage {
    pub usage: Vec<SavedAgentUse>,
    pub complete: bool,
    pub unreadable: Vec<UnreadableSavedAgent>,
}
