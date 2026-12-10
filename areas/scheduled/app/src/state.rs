//! What the page has selected, and what its last action came to. The
//! editor's draft is [`crate::draft`]'s.

use ahjo_scheduled_contract::{SUCCESS, SendEntry};

#[derive(Default)]
pub struct Scheduled {
    /// (node, prompt id).
    pub selected: Option<(String, String)>,
    pub notice: Option<String>,
    pub error: Option<String>,
    /// An act on the shown prompt (pause, resume, send, delete) is
    /// unanswered.
    pub busy: bool,
}

impl Scheduled {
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
