//! Typed issue commands shared by the node and clients.
use crate::{Item, Line, Listed};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// List issues in configured projects.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListIssues {
    /// Include closed items.
    #[serde(default)]
    pub all: bool,
    /// Only this project: its name as the list shows it, or the last part of
    /// that name (ahjo for /srv/ahjo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct IssuesListed {
    pub node: String,
    pub projects: Vec<Listed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<String>,
}
/// Search issues by words in their text and metadata.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchIssues {
    pub query: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct IssueMatch {
    pub project: String,
    #[serde(flatten)]
    pub item: Line,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct IssuesFound {
    pub node: String,
    pub items: Vec<IssueMatch>,
}
/// Show an issue and its family.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowIssue {
    #[serde(rename = "ref")]
    pub reference: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct IssueShown {
    pub node: String,
    pub item: Item,
    pub line: String,
    pub family: Vec<Item>,
}
/// File an issue in a configured project.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateIssue {
    /// The project: its name as the list shows it, or the last part of that
    /// name (ahjo for /srv/ahjo).
    pub project: String,
    pub title: String,
    pub description: String,
    #[serde(rename = "type", default)]
    pub kind: IssueKind,
}
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    #[default]
    Bug,
    Task,
    Feature,
}
impl IssueKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Task => "task",
            Self::Feature => "feature",
        }
    }
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct IssueCreated {
    pub reference: String,
}

/// Read one item's text from the last snapshot, falling back to its tracker.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadSnapshot {
    pub reference: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SnapshotTextRead {
    pub text: String,
}
/// Search the last snapshot without refreshing it, including its private text.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSnapshot {
    pub query: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SnapshotMatches {
    pub references: Vec<String>,
}
ahjo_core::typed_commands! {
    names NAMES;
    ListIssues => "issue_list", IssuesListed, timeout Duration::from_secs(35);
    SearchIssues => "issue_search", IssuesFound, timeout Duration::from_secs(35);
    ShowIssue => "issue_show", IssueShown, timeout Duration::from_secs(95);
    CreateIssue => "issue_create", IssueCreated, timeout Duration::from_secs(95);
    ReadSnapshot => "issue_read_snapshot", SnapshotTextRead, timeout Duration::from_secs(30);
    SearchSnapshot => "issue_search_snapshot", SnapshotMatches, timeout Duration::from_secs(30);
}
