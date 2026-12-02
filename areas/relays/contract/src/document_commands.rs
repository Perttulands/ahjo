//! Inputs and outputs of whole-relay authoring commands.
use crate::{DocumentChanges, Relay, Report};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// Read a relay or example as its stored TOML document.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRelay {
    /// The relay's slug or id.
    #[schemars(extend("x-ahjo-cli-positional" = true))]
    pub relay: Option<String>,
    /// The name of an example from relay list-examples.
    pub example: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExportedRelay {
    /// The exact TOML text, including its revision.
    #[schemars(extend("x-ahjo-cli-toml" = true))]
    pub document: String,
}

/// Create or replace a relay from its TOML document, or preview the change.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyRelay {
    /// TOML text over MCP. On the command line, a local file or - for stdin.
    #[schemars(schema_with = "document_schema", extend("x-ahjo-cli-file" = true))]
    pub document: String,
    /// Compute the change and validation while leaving files as they are.
    #[serde(default)]
    pub dry_run: bool,
}

fn document_schema(generator: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "contentMediaType": "application/toml",
        "contentSchema": generator.subschema_for::<Relay>(),
    })
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AppliedRelay {
    /// The slug named in the document.
    pub relay: String,
    pub rev: i64,
    /// Whether the relay can run as it is saved (or would be): no errors
    /// and nothing unwired that keeps it from running, as relay validate
    /// says. The command line exits 1 when it is not.
    #[schemars(extend("x-ahjo-cli-ok" = true))]
    pub valid: bool,
    pub assigned_ids: Vec<String>,
    pub changed: DocumentChanges,
    pub validation: Report,
    /// After a dry run, the apply itself, of the same document: over MCP
    /// relay_apply without dry_run; the command line adds the file it read.
    /// After an apply, the run command when valid, else the export.
    pub next: String,
}
