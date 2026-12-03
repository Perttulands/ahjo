//! Relay wire types shared by the node and its clients. This crate does no I/O.

use serde::{Deserialize, Serialize};

pub mod patch;
pub use ahjo_relay_model::*;

pub const WATCH: u8 = 0xa8;
pub const WATCH_RUNS: u8 = 0xa9;
/// Turns on (`[WATCH_RUN_CHANGES, 1]`) or off a [`RUN_CHANGED`] frame for
/// each change to a run: no first frame, and nothing of the run but what
/// says it changed, for a page that reads its runs itself.
pub const WATCH_RUN_CHANGES: u8 = 0xaa;
pub const SNAPSHOT: u8 = 0xa0;
pub const RUNS_SNAPSHOT: u8 = 0xa1;
/// A run changed: a [`RunChange`] as JSON.
pub const RUN_CHANGED: u8 = 0xa2;
/// Every frame kind of the relays area.
pub const KINDS: ahjo_core::frame::Kinds = &[0xa0..=0xa2, 0xa8..=0xaa];
/// The frames the Relays page takes: its relays and its runs.
pub const PAGE_KINDS: ahjo_core::frame::Kinds = &[0xa0..=0xa1, 0xa8..=0xa9];

fn framed(kind: u8, body: &impl Serialize) -> Vec<u8> {
    let mut frame = vec![kind];
    serde_json::to_writer(&mut frame, body).expect("relay frames are JSON");
    frame
}

/// `0xa0` and the node's relays as JSON.
pub fn snapshot(snapshot: &RelaySnapshot) -> Vec<u8> {
    framed(SNAPSHOT, snapshot)
}

/// `0xa1` and runs as JSON: every run at first, then each run as it changes.
pub fn runs_snapshot(runs: &[RunProjection]) -> Vec<u8> {
    framed(RUNS_SNAPSHOT, &runs)
}

/// `0xa2` and which run changed as JSON.
pub fn run_changed(change: &RunChange) -> Vec<u8> {
    framed(RUN_CHANGED, change)
}

/// Which run changed and where it now stands. After changes came faster
/// than they were read, `run_id` is empty: some runs changed.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RunChange {
    pub run_id: String,
    pub status: String,
    #[serde(rename = "final")]
    pub r#final: bool,
}

pub mod error {
    pub const BAD_REQUEST: &str = "bad_request";
    pub const NOT_FOUND: &str = "not_found";
    pub const CONFLICT: &str = "conflict";
    pub const RUN_ADMISSION_FAILED: &str = "run_admission_failed";
    pub const RUN_ERROR: &str = "run_error";
    pub const RUN_FINAL: &str = "run_final";
    pub const NOT_PENDING: &str = "not_pending";
    pub const PRECONDITION_REQUIRED: &str = "precondition_required";
    pub const RELAY_EXISTS: &str = "relay_exists";
    pub const ALREADY_EXISTS: &str = "already_exists";
    pub const DUPLICATE_WIRE: &str = "duplicate_wire";
    pub const INPUT_OCCUPIED: &str = "input_occupied";
    pub const INVALID_ISSUE_REF: &str = "invalid_issue_ref";
    pub const INVALID_CODE_GATE_PROFILE: &str = "invalid_code_gate_profile";
    pub const INVALID_LEAD_SEAT: &str = "invalid_lead_seat";
    pub const INVALID_DEFINITION: &str = "invalid_definition";
    pub const INVALID_GATE_KIND: &str = "invalid_gate_kind";
    pub const INVALID_LIMIT: &str = "invalid_limit";
    pub const INVALID_RELAY_INPUT: &str = "invalid_relay_input";
    pub const INVALID_RELAY_OUTPUT: &str = "invalid_relay_output";
    pub const INVALID_CARD_RESTORE: &str = "invalid_card_restore";
    pub const COMMENT_AUTHOR_MISMATCH: &str = "comment_author_mismatch";
    pub const COMMENT_TOO_LARGE: &str = "comment_too_large";
    pub const INVALID_COMMENT_PATCH: &str = "invalid_comment_patch";
    pub const INVALID_PORT: &str = "invalid_port";
    pub const INVALID_PORT_DIRECTION: &str = "invalid_port_direction";
    pub const INVALID_SEAT_SETTINGS: &str = "invalid_seat_settings";
    pub const INVALID_TYPE_CHANGE: &str = "invalid_type_change";
    pub const IO: &str = "io";
    pub const RELATIVE_FILE_REFERENCE: &str = "relative_file_reference";
    pub const SELF_WIRE: &str = "self_wire";
    pub const SEAT_CHOICE_REQUIRED: &str = "seat_choice_required";
    pub const UNSUPPORTED_STEP_FORMATION: &str = "unsupported_step_formation";
    pub const UNSUPPORTED_SCHEMA: &str = "unsupported_schema";
    pub const INVALID_DEFINITION_SOURCE: &str = "invalid_definition_source";
}

/// Recover the structured findings carried in a rejected run's core error.
pub fn admission_findings(error: &ahjo_core::Error) -> Option<Vec<Finding>> {
    if error.code != error::RUN_ADMISSION_FAILED {
        return None;
    }
    let json = error.message.strip_prefix("run admission failed: ")?;
    serde_json::from_str(json).ok()
}

/// A watch frame carries exactly one byte; zero turns the subscription off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watch(pub bool);
impl Watch {
    pub fn encode(self) -> [u8; 1] {
        [u8::from(self.0)]
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [value] => Some(Self(*value != 0)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelaySnapshot {
    pub relays: Vec<RelayListing>,
}
/// Both the initial snapshot and incremental updates use this payload.
pub type RunsSnapshot = Vec<RunProjection>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct EditLayout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrange: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards: Option<Vec<LayoutCard>>,
    /// With `cards`: false puts them back as places nobody chose by hand,
    /// as an undo of Arrange does; by hand unless said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<LayoutEdge>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct AgentSeat {
    pub dispatch_id: String,
    pub seat_id: String,
    pub node: String,
    /// The session's name.
    pub session: String,
    /// The backend session id used to open it.
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<u32>,
    pub outcome: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<SeatWait>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SeatWait {
    pub state: String,
    pub detail: String,
    pub since: String,
    pub seq: u64,
}

pub mod commands;
pub mod document;
pub mod document_commands;
pub mod run_commands;
