//! What the page has selected and is editing. A form that has changed is
//! left only by asking twice within three seconds, as CHROTE's.

use ahjo_scheduled_contract::{SUCCESS, SendEntry};

use crate::form::PromptForm;

/// How long a second ask to discard is taken as meaning it.
pub const CONFIRM_MS: u64 = 3_000;

#[derive(Default)]
pub struct Scheduled {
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

impl Scheduled {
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
