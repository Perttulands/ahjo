//! A session's launch, kill, rename, mouse and look, called as the node's
//! commands. Each answer becomes the notice a frame once carried, heard in
//! the page's window.

use super::page::Terminals;
use crate::remote::{Action, Notice};
use ahjo_core::{Error, NodeId, TypedCommand};
use ahjo_terminals_contract::Launch;
use ahjo_terminals_contract::commands::{
    MouseMode, MouseSet, SessionDelete, SessionEdit, SessionEditMouse, SessionLaunch,
    SessionMarkSeen,
};
use gpui::{AppContext, Context};
use std::num::NonZeroU16;

impl Terminals {
    /// Calls `action`'s command on `node`.
    pub(super) fn call_action(&mut self, node: String, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Launch { id, launch, brief } => {
                let input = session_launch(&launch, brief);
                self.answer(node, input, cx, move |answer| {
                    let (ok, text) = match answer {
                        Ok(l) => match l.warning {
                            Some(warning) => (true, format!("{}\0{warning}", l.session)),
                            None => (true, l.session),
                        },
                        Err(e) => (false, e.message),
                    };
                    Some(Notice::Launched { id, ok, text })
                });
            }
            Action::Delete { id, session } => {
                self.answer(node, SessionDelete { session }, cx, move |answer| {
                    let (ok, text) = said(answer.map(|k| k.session));
                    Some(Notice::Deleted { id, ok, text })
                });
            }
            Action::Rename { id, session, name } => {
                self.answer(node, SessionEdit { session, name }, cx, move |answer| {
                    let (ok, text) = said(answer.map(|r| r.session));
                    Some(Notice::Renamed { id, ok, text })
                });
            }
            Action::Mouse { id, on } => {
                let mouse = if on { MouseMode::On } else { MouseMode::Off };
                self.answer(node, SessionEditMouse { mouse }, cx, move |answer| {
                    let (ok, text) = match answer {
                        Ok(set) => (set.failures.is_empty(), mouse_words(&set, on)),
                        Err(e) => (false, e.message),
                    };
                    Some(Notice::Moused { id, ok, text })
                });
            }
            Action::Seen { session, at } => {
                let seen = SessionMarkSeen {
                    session,
                    at: Some(at),
                };
                self.answer(node, seen, cx, |answer| {
                    if let Err(e) = answer {
                        log::warn!("marking a report seen: {}", e.message);
                    }
                    None
                });
            }
        }
    }

    /// Calls the command; what `heard` makes of its answer is handled as
    /// the node's news is.
    fn answer<C: TypedCommand>(
        &mut self,
        node: String,
        input: C,
        cx: &mut Context<Self>,
        heard: impl FnOnce(Result<C::Output, Error>) -> Option<Notice> + 'static,
    ) {
        let asked = self.host.call(NodeId(node.clone()), input, cx);
        let window = self.window;
        cx.spawn(async move |page, cx| {
            let Some(notice) = heard(asked.await) else {
                return;
            };
            let _ = cx.update_window(window, |_, window, cx| {
                page.update(cx, |page, cx| {
                    page.notice(&node, notice, window, cx);
                    page.after_news(cx);
                })
            });
        })
        .detach();
    }
}

/// What a launch asks of the node's `session_launch`.
fn session_launch(l: &Launch, brief: Option<String>) -> SessionLaunch {
    let grid = l
        .size
        .and_then(|(cols, rows)| Some((NonZeroU16::new(cols)?, NonZeroU16::new(rows)?)));
    SessionLaunch {
        // A session whose folder is not known starts at home.
        folder: if l.folder.is_empty() {
            "~".into()
        } else {
            l.folder.clone()
        },
        brief,
        issue: None,
        harness: Some(l.harness.clone()),
        name: Some(l.name.clone()),
        flags: Some(l.flags.clone()),
        cols: grid.map(|(cols, _)| cols),
        rows: grid.map(|(_, rows)| rows),
        install_completion_hooks: Some(l.install_completion_hooks),
        user: (!l.user.is_empty()).then(|| l.user.clone()),
    }
}

fn said(answer: Result<String, Error>) -> (bool, String) {
    match answer {
        Ok(session) => (true, session),
        Err(e) => (false, e.message),
    }
}

/// `mouse on, on 2 of 2 tmux servers`, then each failure.
fn mouse_words(set: &MouseSet, on: bool) -> String {
    let mut text = format!(
        "mouse {}, on {} of {} tmux servers",
        if on { "on" } else { "off" },
        set.applied,
        set.total
    );
    for failure in &set.failures {
        text.push_str("; ");
        text.push_str(failure);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's launch is the CLI's `session launch`, and may carry a
    /// brief as the CLI's does.
    #[test]
    fn a_launch_asks_what_the_cli_asks() {
        let launch = Launch {
            harness: "claude".into(),
            folder: String::new(),
            name: "work".into(),
            flags: "--x".into(),
            user: String::new(),
            install_completion_hooks: true,
            size: Some((90, 28)),
        };
        let asked = session_launch(&launch, Some("Fix the bug.".into()));
        let json = serde_json::to_value(&asked).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"folder": "~", "brief": "Fix the bug.", "issue": null,
                "harness": "claude", "name": "work", "flags": "--x", "cols": 90, "rows": 28,
                "install_completion_hooks": true, "user": null})
        );
        let no_grid = session_launch(
            &Launch {
                size: None,
                user: "alice".into(),
                ..launch
            },
            None,
        );
        assert_eq!((no_grid.cols, no_grid.rows), (None, None));
        assert_eq!(no_grid.user.as_deref(), Some("alice"));
    }
}
