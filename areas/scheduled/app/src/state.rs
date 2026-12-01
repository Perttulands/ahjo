//! Scheduled prompts as each node keeps them (`/api/scheduled-prompts`): what
//! the page has read, selected and is editing. A form that has changed is
//! left only by asking twice within three seconds, as CHROTE's.

use std::collections::BTreeMap;

use ahjo_scheduled_contract::{Envelope, SUCCESS, ScheduledPrompt, SendEntry};
use serde::Deserialize;

use crate::form::PromptForm;

/// How long a second ask to discard is taken as meaning it.
pub const CONFIRM_MS: u64 = 3_000;

/// One node's prompts as last read.
#[derive(Default)]
pub struct NodePrompts {
    pub list: Option<Vec<ScheduledPrompt>>,
    pub error: Option<String>,
    pub reading: bool,
    /// An invalidation arrived while the current read was in flight.
    pub reread: bool,
}

#[derive(Default)]
pub struct Scheduled {
    pub nodes: BTreeMap<String, NodePrompts>,
    /// (node, prompt id).
    pub selected: Option<(String, String)>,
    pub form: Option<PromptForm>,
    pub dirty: bool,
    /// When a discard was asked for once, Unix ms.
    pub discard_armed: Option<u64>,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Deserialize)]
struct Prompts {
    scheduled_prompts: Vec<ScheduledPrompt>,
}

#[derive(Deserialize)]
pub struct Saved {
    pub scheduled_prompt: ScheduledPrompt,
    pub send: Option<SendEntry>,
}

/// The data of a CHROTE envelope, or the error's words.
pub fn data<T: serde::de::DeserializeOwned>(status: u16, body: &[u8]) -> Result<T, String> {
    match serde_json::from_slice::<Envelope>(body) {
        Ok(Envelope {
            success: true,
            data: Some(d),
            ..
        }) => serde_json::from_value(d).map_err(|e| format!("The node's answer did not read: {e}")),
        Ok(Envelope { error: Some(e), .. }) => Err(e.message),
        _ => {
            let text = String::from_utf8_lossy(body).trim().to_string();
            Err(if text.is_empty() {
                format!("The node answered {status}.")
            } else {
                text
            })
        }
    }
}

impl NodePrompts {
    pub fn listed(&mut self, status: u16, body: &[u8]) {
        self.reading = false;
        match data::<Prompts>(status, body) {
            Ok(t) => {
                self.list = Some(t.scheduled_prompts);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// A prompt the node answered with replaces its row, or joins the list.
    pub fn put(&mut self, prompt: ScheduledPrompt) {
        let list = self.list.get_or_insert_default();
        match list.iter_mut().find(|t| t.id == prompt.id) {
            Some(row) => *row = prompt,
            None => list.push(prompt),
        }
    }
}

impl Scheduled {
    pub fn prompt(&self, node: &str, id: &str) -> Option<&ScheduledPrompt> {
        self.nodes
            .get(node)?
            .list
            .as_ref()?
            .iter()
            .find(|t| t.id == id)
    }

    pub fn selected_prompt(&self) -> Option<(&str, &ScheduledPrompt)> {
        let (node, id) = self.selected.as_ref()?;
        Some((node.as_str(), self.prompt(node, id)?))
    }

    /// Whether the form may be left now. A changed form asks first: the
    /// same gesture again within three seconds discards it.
    pub fn may_leave(&mut self, now: u64) -> bool {
        if self.form.is_none() || !self.dirty {
            return true;
        }
        if self
            .discard_armed
            .is_some_and(|at| now.saturating_sub(at) < CONFIRM_MS)
        {
            self.discard_armed = None;
            return true;
        }
        self.discard_armed = Some(now);
        self.notice =
            Some("This prompt has unsaved changes. Do the same once more to discard them.".into());
        false
    }

    pub fn open(&mut self, form: PromptForm, now: u64) -> bool {
        if !self.may_leave(now) {
            return false;
        }
        self.form = Some(form);
        self.dirty = false;
        self.notice = None;
        self.error = None;
        true
    }

    pub fn close(&mut self, now: u64) {
        if self.may_leave(now) {
            self.form = None;
            self.dirty = false;
        }
    }

    pub fn change(&mut self, f: impl FnOnce(&mut PromptForm)) {
        if let Some(form) = &mut self.form {
            f(form);
            self.dirty = true;
            self.notice = None;
        }
    }

    /// The words after a Send now, CHROTE's.
    pub fn sent_words(send: &SendEntry, targets: usize) -> String {
        let total = if send.targets.is_empty() {
            targets
        } else {
            send.targets.len()
        };
        let delivered = send.targets.iter().filter(|t| t.status == SUCCESS).count();
        if send.status == SUCCESS {
            format!(
                "Sent to {total} {}.",
                if total == 1 { "session" } else { "sessions" }
            )
        } else {
            let why = if send.message.is_empty() {
                "delivery failed"
            } else {
                &send.message
            };
            format!("Sent to {delivered} of {total}: {why}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::PromptForm;

    #[test]
    fn a_changed_form_is_left_only_when_asked_twice() {
        let mut s = Scheduled::default();
        assert!(s.open(PromptForm::new("n", vec![]), 0));
        s.change(|f| f.prompt = "x".into());
        assert!(!s.open(PromptForm::new("n", vec![]), 1_000));
        assert!(s.notice.as_deref().unwrap().contains("once more"));
        assert!(s.open(PromptForm::new("n", vec![]), 2_000), "asked twice");
        s.change(|f| f.prompt = "y".into());
        assert!(!s.open(PromptForm::new("n", vec![]), 10_000));
        assert!(!s.open(PromptForm::new("n", vec![]), 14_000), "too late");
    }

    #[test]
    fn envelopes_give_their_data_or_the_errors_words() {
        let refused =
            br#"{"success":false,"error":{"code":"BAD_REQUEST","message":"invalid scheduled prompt: prompt is required"},"timestamp":"x"}"#;
        assert_eq!(
            data::<Prompts>(400, refused).err().as_deref(),
            Some("invalid scheduled prompt: prompt is required")
        );
        let mut n = NodePrompts::default();
        n.listed(200, br#"{"success":true,"data":{"scheduled_prompts":[{"id":"tsk_1","name":"a","prompt":"p","targets":[{"session_name":"ops"}],"schedule":{"type":"interval","every_minutes":5,"timezone":"UTC"},"enabled":true,"paused":false,"next_send":"2026-06-27T14:05:00Z","created_at":"2026-06-27T14:00:00Z","updated_at":"2026-06-27T14:00:00Z"}]},"timestamp":"x"}"#);
        assert_eq!(n.list.as_ref().unwrap()[0].targets[0].session_name, "ops");
    }
}
