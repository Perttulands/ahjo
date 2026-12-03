//! Scheduled prompts as each node keeps them (`scheduled_list`): what
//! the page has read, selected and is editing. A form that has changed is
//! left only by asking twice within three seconds, as CHROTE's.

use std::collections::BTreeMap;

use ahjo_scheduled_contract::{SUCCESS, ScheduledPrompt, SendEntry};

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
    /// The read last asked for: only its answer is taken.
    asked: u64,
}

/// Something a node was asked for that does not tell the page when it
/// changes (its timers): as last read, or why it could not be.
pub struct Reading<T> {
    pub value: Option<T>,
    pub error: Option<String>,
    /// What the node could read only in part, as it said.
    pub notes: Vec<String>,
    pub reading: bool,
    /// The read last asked for: only its answer is taken.
    asked: u64,
}

impl<T> Default for Reading<T> {
    fn default() -> Self {
        Reading {
            value: None,
            error: None,
            notes: vec![],
            reading: false,
            asked: 0,
        }
    }
}

impl<T> Reading<T> {
    /// A read asked for: its stamp, which its answer brings back.
    pub fn ask(&mut self) -> u64 {
        self.reading = true;
        self.asked += 1;
        self.asked
    }

    /// Whether an answer is to the read last asked for; an older one,
    /// arriving late, is dropped.
    pub fn latest(&self, stamp: u64) -> bool {
        stamp == self.asked
    }

    /// Forgets what was read (the node's link is not open): nothing of it
    /// is drawn as current, and an answer already on its way is dropped.
    pub fn forget(&mut self) {
        *self = Reading {
            asked: self.asked + 1,
            ..Reading::default()
        };
    }

    /// The node's answer. A failed read keeps what was read before, with
    /// why it is not newer.
    pub fn done(&mut self, answer: Result<T, String>) {
        self.reading = false;
        match answer {
            Ok(value) => {
                self.value = Some(value);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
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

impl NodePrompts {
    /// A read asked for: its stamp, which its answer brings back.
    pub fn ask(&mut self) -> u64 {
        self.reading = true;
        self.asked += 1;
        self.asked
    }

    /// Whether an answer is to the read last asked for; one asked before
    /// the node's prompts were forgotten is dropped.
    pub fn latest(&self, stamp: u64) -> bool {
        stamp == self.asked
    }

    /// Forgets the node's prompts (its link is not open): nothing of them
    /// is drawn as current, and an answer already on its way is dropped.
    pub fn forget(&mut self) {
        *self = NodePrompts {
            asked: self.asked + 1,
            ..NodePrompts::default()
        };
    }

    /// The node's prompts as read, or why they could not be.
    pub fn listed(&mut self, answer: Result<Vec<ScheduledPrompt>, String>) {
        self.reading = false;
        match answer {
            Ok(prompts) => {
                self.list = Some(prompts);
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
    fn a_late_answer_to_an_older_read_leaves_the_newer_one() {
        // Last week's timers asked, then this week's; this week's answer
        // comes first, last week's after it.
        let mut r: Reading<Vec<&str>> = Reading::default();
        let last_week = r.ask();
        let this_week = r.ask();
        assert!(r.latest(this_week));
        r.done(Ok(vec!["this week"]));
        assert!(!r.latest(last_week), "the older answer is dropped");
        assert_eq!(r.value, Some(vec!["this week"]));
        assert!(!r.reading);
    }

    #[test]
    fn an_answer_asked_before_a_forget_is_dropped() {
        let mut r: Reading<Vec<&str>> = Reading::default();
        r.done(Ok(vec!["before"]));
        let asked = r.ask();
        r.forget();
        assert!(!r.latest(asked), "the answer on its way is dropped");
        assert_eq!(r.value, None);
        let mut n = NodePrompts::default();
        let asked = n.ask();
        n.forget();
        assert!(!n.latest(asked));
        assert!(!n.reading && n.list.is_none());
    }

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
}
