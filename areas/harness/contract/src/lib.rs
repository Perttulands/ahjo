//! The Harness channel (0x80–0x8f, `docs/protocol.md`, Harness): each node's
//! report of its harnesses, tools, skills checkouts and skills, and the
//! reading of it the page shows (`ui/src/agents/drift.ts`, line for line).
//! Plain data; nothing here draws or sends.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod agents;
pub mod commands;
pub mod quota;
pub mod shape;

pub const FAILED: &str = "harness_failed";
pub const FETCH_FAILED: &str = "harness_fetch_failed";

pub const WATCH: u8 = 0x80;
pub const SYNC: u8 = 0x81;
/// Link a checkout's skills into the folders missing them: id, checkout.
pub const LINK: u8 = 0x82;
pub const REPORT: u8 = 0x88;
pub const SYNCED: u8 = 0x89;
/// A link's answer: id, ok, then the links made as JSON
/// (`[{"skill","folder"}]`) or the error.
pub const LINKED: u8 = 0x8a;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Setting {
    pub path: String,
    pub present: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<String>,
    pub signed_in: Option<bool>,
    #[serde(default)]
    pub credentials_present: bool,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Checkout {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    pub fetch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_error: Option<String>,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default)]
    pub dirty: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Location {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    #[serde(default)]
    pub behind: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Skill {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    #[serde(default)]
    pub behind: u32,
    /// Its state in each skills folder, by folder id.
    #[serde(default)]
    pub links: BTreeMap<String, String>,
    #[serde(default)]
    pub locations: BTreeMap<String, Location>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Folder {
    pub id: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
pub struct Report {
    #[serde(default)]
    pub home_dir: String,
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub checkouts: Vec<Checkout>,
    #[serde(default)]
    pub skills: Vec<Skill>,
}
