//! A prompt's changed sends as its file and the node's answers keep them,
//! against frozen copies of the document and the listing as they were
//! before them: an old file reads and is written byte for byte as before,
//! this app reads both, and an old reader refuses a document that has
//! them rather than read it as its plain schedule.

use std::collections::BTreeMap;

use ahjo_scheduled_contract::schedule::{ScheduledSend, SendChange};
use ahjo_scheduled_contract::{
    AuditEntry, ChangedSend, Schedule, ScheduledPrompt, SendEntry, Sending, Target,
};
use jiff::Timestamp;
use serde::Deserialize;

/// `ScheduledPrompt` as it was before changed sends (ahjo-ndec.6), as a
/// node or app of that time reads it: every field it knew, unknown ones
/// refused.
#[derive(Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct OldScheduledPrompt {
    id: String,
    name: String,
    prompt: String,
    targets: Vec<Target>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    session_ids: BTreeMap<String, String>,
    schedule: Schedule,
    enabled: bool,
    paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_send: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_send: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    last_status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    created_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    updated_by: String,
    created_at: Timestamp,
    updated_at: Timestamp,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent_sends: Vec<SendEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    audit: Vec<AuditEntry>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    held: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    replaced: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sending: Option<Sending>,
}

/// The listing's prompt as it was then: in full, or its summary, which
/// does not refuse fields it does not know.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
#[allow(dead_code)]
enum OldListedPrompt {
    Full(Box<OldScheduledPrompt>),
    Summary(Box<serde_json::Value>),
}

/// A daily prompt's file as a node wrote it before changed sends, every
/// field there, byte for byte.
const OLD_FILE: &str = r#"{
  "id": "tsk_daily",
  "name": "Morning",
  "prompt": "Say what you did",
  "targets": [
    {
      "session_name": "ops"
    }
  ],
  "session_ids": {
    "ops": "$3 4242:1731920000"
  },
  "schedule": {
    "type": "cron",
    "expression": "0 9 * * *",
    "timezone": "Europe/Helsinki"
  },
  "enabled": true,
  "paused": false,
  "next_send": "2026-12-01T07:00:00Z",
  "last_send": "2026-11-30T07:00:01Z",
  "last_status": "success",
  "created_by": "user",
  "updated_by": "user",
  "created_at": "2026-11-01T00:00:00Z",
  "updated_at": "2026-11-30T07:00:01Z",
  "recent_sends": [
    {
      "id": "send_1",
      "trigger": "scheduled",
      "started_at": "2026-11-30T07:00:00Z",
      "finished_at": "2026-11-30T07:00:01Z",
      "status": "success",
      "targets": [
        {
          "session_name": "ops",
          "status": "success",
          "pane": "%7",
          "submit_key_dispatched": true,
          "message": "pasted; submit key dispatched (application acceptance unconfirmed)"
        }
      ]
    }
  ],
  "audit": [
    {
      "at": "2026-11-01T00:00:00Z",
      "actor": "user",
      "action": "created"
    }
  ]
}"#;

/// The same prompt with Tuesday's send moved to Thursday afternoon and
/// Wednesday's skipped.
fn changed_document() -> String {
    let mut document: serde_json::Value = serde_json::from_str(OLD_FILE).unwrap();
    document["changed_sends"] = serde_json::json!([
        {"nominal": "2026-12-01T07:00:00Z", "change": {"move_to": "2026-12-03T13:00:00Z"}},
        {"nominal": "2026-12-02T07:00:00Z", "change": "skip"},
    ]);
    document.to_string()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

#[test]
fn an_old_file_reads_and_is_written_byte_for_byte_as_before() {
    let prompt: ScheduledPrompt = serde_json::from_str(OLD_FILE).unwrap();
    assert!(prompt.changed_sends.is_empty());
    assert_eq!(serde_json::to_string_pretty(&prompt).unwrap(), OLD_FILE);
    let old: OldScheduledPrompt = serde_json::from_str(OLD_FILE).unwrap();
    assert_eq!(
        serde_json::to_string_pretty(&prompt).unwrap(),
        serde_json::to_string_pretty(&old).unwrap(),
        "as the old node writes it"
    );
    // With nothing changed, its next send is the node's.
    assert_eq!(
        prompt.next_scheduled_send(at("2026-11-30T12:00:00Z")),
        Ok(Some(ScheduledSend::unchanged(at("2026-12-01T07:00:00Z"))))
    );
}

#[test]
fn the_app_reads_a_document_with_changed_sends_and_writes_it_back_whole() {
    let raw = changed_document();
    let prompt: ScheduledPrompt = serde_json::from_str(&raw).unwrap();
    assert_eq!(
        prompt.changed_sends,
        [
            ChangedSend {
                nominal: at("2026-12-01T07:00:00Z"),
                change: SendChange::MoveTo(at("2026-12-03T13:00:00Z")),
            },
            ChangedSend {
                nominal: at("2026-12-02T07:00:00Z"),
                change: SendChange::Skip,
            },
        ]
    );
    // Apart from the text and the targets, which read as before.
    assert_eq!(prompt.prompt, "Say what you did");
    assert_eq!(prompt.targets.len(), 1);
    let changes = prompt.send_changes().unwrap();
    assert_eq!(
        changes.get(at("2026-12-02T07:00:00Z")),
        Some(SendChange::Skip)
    );
    let again: ScheduledPrompt =
        serde_json::from_str(&serde_json::to_string(&prompt).unwrap()).unwrap();
    assert_eq!(again, prompt);
    let written: serde_json::Value = serde_json::to_value(&prompt).unwrap();
    assert_eq!(
        written["changed_sends"][0]["change"]["move_to"],
        "2026-12-03T13:00:00Z"
    );
    assert_eq!(written["changed_sends"][1]["change"], "skip");
}

/// Monday noon, Helsinki: Tuesday's send went to Thursday, so Thursday's
/// own 09:00 is next, then the moved one; skipped Wednesday never is.
#[test]
fn the_next_send_is_the_one_that_goes() {
    let prompt: ScheduledPrompt = serde_json::from_str(&changed_document()).unwrap();
    let monday = at("2026-11-30T10:00:00Z");
    assert_eq!(
        prompt.next_scheduled_send(monday),
        Ok(Some(ScheduledSend::unchanged(at("2026-12-03T07:00:00Z"))))
    );
    let thursday_morning = at("2026-12-03T08:00:00Z");
    let mut later = prompt.clone();
    later.next_send = Some(at("2026-12-04T07:00:00Z"));
    assert_eq!(
        later.next_scheduled_send(thursday_morning),
        Ok(Some(ScheduledSend {
            nominal: at("2026-12-01T07:00:00Z"),
            effective: at("2026-12-03T13:00:00Z"),
        }))
    );
    let mut paused = prompt;
    paused.next_send = None;
    assert_eq!(paused.next_scheduled_send(monday), Ok(None));
}

/// Changes on a schedule they do not suit are said, not read as nothing.
#[test]
fn changes_that_do_not_suit_the_schedule_are_refused() {
    let mut prompt: ScheduledPrompt = serde_json::from_str(&changed_document()).unwrap();
    prompt.schedule = Schedule {
        kind: "interval".into(),
        every_minutes: 60,
        ..Schedule::default()
    };
    let refused = prompt.send_changes().unwrap_err();
    assert!(refused.0.contains("cron"), "{refused}");
    assert!(
        prompt
            .next_scheduled_send(at("2026-11-30T10:00:00Z"))
            .is_err()
    );
}

#[test]
fn an_old_reader_refuses_a_document_with_changed_sends() {
    let refused = serde_json::from_str::<OldScheduledPrompt>(&changed_document()).unwrap_err();
    assert!(refused.to_string().contains("changed_sends"), "{refused}");
    // Without changes the new app writes what the old reader reads.
    let prompt: ScheduledPrompt = serde_json::from_str(OLD_FILE).unwrap();
    serde_json::from_str::<OldScheduledPrompt>(&serde_json::to_string(&prompt).unwrap()).unwrap();
}

/// An old app listing in full gets no prompt it could draw as its plain
/// schedule: the listing's untagged prompt falls to a summary, which its
/// Operations page refuses as listed without its text.
#[test]
fn an_old_full_listing_never_reads_a_changed_prompt_in_full() {
    let listed: OldListedPrompt = serde_json::from_str(&changed_document()).unwrap();
    assert!(matches!(listed, OldListedPrompt::Summary(_)), "{listed:?}");
    let listed: OldListedPrompt = serde_json::from_str(OLD_FILE).unwrap();
    assert!(matches!(listed, OldListedPrompt::Full(_)));
}
