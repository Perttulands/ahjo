//! What could be cleared away: tags whose session has ended, and sessions
//! quiet for a day or more. The page offers them once, quietly; its list
//! shows each quiet session as one that can end or one that is kept, with
//! why, and ends the ones the user leaves selected. Only live work keeps a
//! session (desk AH96): its agent works, it waits for an answer in its
//! terminal, it is the session being typed into, or a scheduled prompt or
//! a running relay sends to it. An open desk ask does not: when the user
//! answers, a fresh session starts on the ask. What was offered and waved
//! away is not offered again until something new joins it.

use super::selection::Pick;
use super::sessions::{Key, waiting};
use super::workspace::Workspace;
use ahjo_terminals_contract::Session;

/// How long a session sits quiet before it is offered for ending.
pub const IDLE_LONG_MS: u64 = 24 * 60 * 60 * 1000;

/// Why a quiet session is kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Keep {
    /// Its agent is working: never ended from the list.
    Working,
    /// It waits for the user's answer in its terminal.
    Asks,
    /// It is the session the user types into: the focused window's.
    Typing,
    /// The scheduled prompt of this name sends to it.
    Scheduled(String),
    /// A running relay of this name has a seat in it.
    Relay(String),
}

impl Keep {
    /// The reason, in a few words, beside the session in the list.
    pub fn words(&self) -> String {
        match self {
            Keep::Working => "its agent is working".into(),
            Keep::Asks => "waits for your answer".into(),
            Keep::Typing => "you are typing in it".into(),
            Keep::Scheduled(name) => format!("scheduled prompt \u{201c}{name}\u{201d} sends to it"),
            Keep::Relay(name) => format!("relay \u{201c}{name}\u{201d} is running in it"),
        }
    }

    /// Whether the user may select it to end it anyway.
    pub fn may_end(&self) -> bool {
        !matches!(self, Keep::Working)
    }
}

/// A quiet session in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Key,
    /// How long it has been quiet, in ms.
    pub quiet: u64,
    /// Why it is kept; none when it can end.
    pub keep: Option<Keep>,
}

impl Row {
    /// Whether the user may select it to end it.
    pub fn may_end(&self) -> bool {
        self.keep.as_ref().is_none_or(Keep::may_end)
    }
}

/// A scheduled prompt or running relay that sends to a session: the
/// session's node, the session as the sender names it (`Target::label`)
/// and the sender's name.
#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub node: String,
    pub session: String,
    pub name: String,
}

/// Who sends to sessions: scheduled prompts that will send again and
/// relays still running, as their nodes listed them when the list opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Senders {
    pub scheduled: Vec<Sender>,
    pub relays: Vec<Sender>,
}

impl Senders {
    fn keep(&self, k: &Key) -> Option<Keep> {
        let label = ahjo_scheduled_contract::Target {
            session_name: k.name.clone(),
            unix_user: k.user.clone(),
        }
        .label();
        let to = |s: &&Sender| s.node == k.node && s.session == label;
        if let Some(s) = self.scheduled.iter().find(to) {
            return Some(Keep::Scheduled(s.name.clone()));
        }
        (self.relays.iter().find(to)).map(|s| Keep::Relay(s.name.clone()))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tidy {
    /// Bound tags whose session has ended, each once.
    pub ended: Vec<Key>,
    /// Sessions quiet a day or more: those that can end, the longest
    /// quiet first, then those kept, the same way.
    pub rows: Vec<Row>,
}

impl Tidy {
    pub fn is_empty(&self) -> bool {
        self.ended.is_empty() && self.rows.is_empty()
    }

    /// The rows that can end.
    pub fn can_end(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.keep.is_none())
    }

    /// The rows kept.
    pub fn kept(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.keep.is_some())
    }

    /// The keys of the rows the user may select, as `Key::text`, in the
    /// order drawn: where a Shift+click range runs.
    pub fn selectable(&self) -> Vec<String> {
        (self.rows.iter().filter(|r| r.may_end()))
            .map(|r| r.key.text())
            .collect()
    }

    /// The selection the list opens with: every row that can end.
    pub fn opening_pick(&self) -> Pick {
        Pick {
            keys: self.can_end().map(|r| r.key.text()).collect(),
            anchor: None,
        }
    }

    /// Changes `pick` for a click on row `key`: a plain or Ctrl+click
    /// flips it, a Shift+click selects from the last clicked row to it. A
    /// row that may not end is never selected.
    pub fn click(&self, pick: &mut Pick, key: &str, range: bool) {
        let shown = self.selectable();
        if !shown.iter().any(|k| k == key) {
            return;
        }
        if range {
            pick.range(key, &shown);
        } else {
            pick.toggle(key);
        }
    }

    /// The selected rows, in the order drawn, only those that may end.
    pub fn to_end(&self, pick: &Pick) -> Vec<Key> {
        (self.rows.iter())
            .filter(|r| r.may_end() && pick.has(&r.key.text()))
            .map(|r| r.key.clone())
            .collect()
    }

    /// Every key it holds, as `Key::text`, to remember it waved away.
    pub fn texts(&self) -> Vec<String> {
        let mut out: Vec<String> = self.ended.iter().map(Key::text).collect();
        out.extend(self.rows.iter().map(|r| r.key.text()));
        out.sort();
        out
    }

    /// Whether it holds anything not among `seen`.
    pub fn news(&self, seen: &[String]) -> bool {
        self.texts().iter().any(|k| !seen.contains(k))
    }

    /// The line that offers it: what there is, in a few words. It counts
    /// every quiet session, kept or not: who sends to them is read only
    /// when the list opens.
    pub fn line(&self) -> String {
        let mut parts = vec![];
        match self.ended.len() {
            0 => {}
            1 => parts.push("1 ended session".to_string()),
            n => parts.push(format!("{n} ended sessions")),
        }
        match self.rows.len() {
            0 => {}
            n => parts.push(format!("{n} quiet over a day")),
        }
        parts.join(" \u{b7} ")
    }
}

/// What could be cleared: tags `ended` says have ended, and `sessions`
/// quiet since a day before `now_ms`, each kept or not, `senders` naming
/// those a scheduled prompt or relay sends to.
pub fn find(
    ws: &Workspace,
    ended: impl Fn(&Key) -> bool,
    sessions: &[Session],
    now_ms: u64,
    senders: &Senders,
) -> Tidy {
    let mut out = Tidy::default();
    for b in ws.tabs[..ws.count]
        .iter()
        .flat_map(|t| t.shown())
        .flat_map(|w| &w.sessions)
    {
        if ended(&b.key) && !out.ended.contains(&b.key) {
            out.ended.push(b.key.clone());
        }
    }
    let typing = ws.shown(ws.focus).map(|b| b.key.clone());
    for s in sessions {
        let key = Key::of(s);
        let quiet = now_ms.saturating_sub(s.last.unwrap_or(now_ms));
        if quiet < IDLE_LONG_MS {
            continue;
        }
        let asks = waiting(s).is_some()
            || s.event.as_ref().is_some_and(|e| {
                !e.seen && e.kind == ahjo_terminals_contract::EventKind::NeedsInput
            });
        let keep = if s.active == Some(true) {
            Some(Keep::Working)
        } else if asks {
            Some(Keep::Asks)
        } else if typing.as_ref() == Some(&key) {
            Some(Keep::Typing)
        } else {
            senders.keep(&key)
        };
        out.rows.push(Row { key, quiet, keep });
    }
    out.rows
        .sort_by_key(|r| (r.keep.is_some(), std::cmp::Reverse(r.quiet)));
    out
}

impl Workspace {
    /// Takes the tags of `ended` sessions out of every window; a window
    /// left empty closes, unless it is its tab's last. Returns how many
    /// tags went.
    pub fn clear_ended(&mut self, ended: &[Key]) -> usize {
        let mut gone = 0;
        let focused = self.shown(self.focus).map(|b| b.key.clone());
        for t in &mut self.tabs {
            for w in (0..t.count).rev() {
                let before = t.windows[w].sessions.len();
                t.windows[w].sessions.retain(|b| !ended.contains(&b.key));
                let after = t.windows[w].sessions.len();
                if after == before {
                    continue;
                }
                gone += before - after;
                let win = &mut t.windows[w];
                win.active = win.active.min(after.saturating_sub(1));
                if after == 0 {
                    t.hide(w);
                }
            }
        }
        let n = self.windows().len();
        self.focus = focused
            .and_then(|k| {
                self.windows()
                    .iter()
                    .position(|w| w.shown().is_some_and(|b| b.key == k))
            })
            .unwrap_or(self.focus)
            .min(n - 1);
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::layout::Side;

    const NOW: u64 = 10 * IDLE_LONG_MS;

    fn session(name: &str, idle: u64) -> Session {
        let mut s: Session = serde_json::from_value(serde_json::json!({
            "id": format!("${name}"), "name": name, "panes": [],
            "active": false, "last": NOW - idle,
        }))
        .unwrap();
        s.node = "n".into();
        s
    }

    fn sender(session: &str, name: &str) -> Sender {
        Sender {
            node: "n".into(),
            session: session.into(),
            name: name.into(),
        }
    }

    fn key(name: &str) -> Key {
        Key {
            node: "n".into(),
            user: String::new(),
            name: name.into(),
        }
    }

    #[test]
    fn quiet_sessions_can_end_unless_live_work_keeps_them() {
        let mut ws = Workspace::default();
        ws.bind(0, key("gone"), None);
        ws.split(0, Side::Right);
        ws.bind(1, key("shown"), None);
        ws.split(1, Side::Right);
        ws.bind(2, key("typing"), None);
        ws.focus = 2;
        let mut working = session("working", 3 * IDLE_LONG_MS);
        working.active = Some(true);
        let mut asking = session("asking", 3 * IDLE_LONG_MS);
        asking.event = serde_json::from_value(
            serde_json::json!({"kind": "needs-input", "at": 1, "seen": false}),
        )
        .unwrap();
        let sessions = [
            session("old", 2 * IDLE_LONG_MS),
            session("older", 5 * IDLE_LONG_MS),
            session("fresh", IDLE_LONG_MS / 2),
            // Shown in a window but not typed into: it can end.
            session("shown", 4 * IDLE_LONG_MS),
            session("typing", 4 * IDLE_LONG_MS),
            session("nightly", 2 * IDLE_LONG_MS),
            session("seat", 2 * IDLE_LONG_MS),
            working,
            asking,
        ];
        let senders = Senders {
            scheduled: vec![sender("nightly", "Nightly check")],
            relays: vec![sender("seat", "daily")],
        };
        let t = find(&ws, |k| k.name == "gone", &sessions, NOW, &senders);
        assert_eq!(t.ended, [key("gone")]);
        let can: Vec<&str> = t.can_end().map(|r| r.key.name.as_str()).collect();
        assert_eq!(can, ["older", "shown", "old"], "the longest quiet first");
        let kept: Vec<(&str, String)> = t
            .kept()
            .map(|r| (r.key.name.as_str(), r.keep.as_ref().unwrap().words()))
            .collect();
        assert_eq!(
            kept,
            [
                ("typing", "you are typing in it".to_string()),
                ("working", "its agent is working".to_string()),
                ("asking", "waits for your answer".to_string()),
                (
                    "nightly",
                    "scheduled prompt \u{201c}Nightly check\u{201d} sends to it".to_string()
                ),
                (
                    "seat",
                    "relay \u{201c}daily\u{201d} is running in it".to_string()
                ),
            ]
        );
        assert_eq!(t.line(), "1 ended session \u{b7} 8 quiet over a day");
        // Waved away, it stays quiet until something new joins it.
        let seen = t.texts();
        assert!(!t.news(&seen));
        let more = find(
            &ws,
            |k| k.name == "gone",
            &[session("other", 2 * IDLE_LONG_MS)],
            NOW,
            &Senders::default(),
        );
        assert!(more.news(&seen));
        assert!(
            find(
                &Workspace::default(),
                |_| true,
                &[],
                NOW,
                &Senders::default()
            )
            .is_empty()
        );
    }

    #[test]
    fn the_list_opens_with_what_can_end_and_a_working_session_is_never_ended() {
        let mut working = session("working", 3 * IDLE_LONG_MS);
        working.active = Some(true);
        let sessions = [
            session("a", 4 * IDLE_LONG_MS),
            session("b", 3 * IDLE_LONG_MS),
            session("c", 2 * IDLE_LONG_MS),
            session("nightly", 2 * IDLE_LONG_MS),
            working,
        ];
        let senders = Senders {
            scheduled: vec![sender("nightly", "Nightly")],
            relays: vec![],
        };
        let t = find(&Workspace::default(), |_| false, &sessions, NOW, &senders);
        let names = |keys: Vec<Key>| keys.into_iter().map(|k| k.name).collect::<Vec<_>>();
        let mut pick = t.opening_pick();
        assert_eq!(names(t.to_end(&pick)), ["a", "b", "c"]);
        // A click takes one out, and puts it back.
        t.click(&mut pick, &key("b").text(), false);
        assert_eq!(names(t.to_end(&pick)), ["a", "c"]);
        // A kept session can be added; a working one cannot.
        t.click(&mut pick, &key("nightly").text(), false);
        t.click(&mut pick, &key("working").text(), false);
        assert_eq!(names(t.to_end(&pick)), ["a", "c", "nightly"]);
        // Shift+click runs from the last clicked row over the rows that may end.
        let mut pick = crate::store::selection::Pick::default();
        t.click(&mut pick, &key("a").text(), false);
        t.click(&mut pick, &key("nightly").text(), true);
        assert_eq!(names(t.to_end(&pick)), ["a", "b", "c", "nightly"]);
    }

    #[test]
    fn clearing_ended_tags_closes_the_windows_they_leave_empty() {
        let mut ws = Workspace::default();
        ws.bind(0, key("gone"), None);
        ws.split(0, Side::Right);
        ws.bind(1, key("kept"), None);
        ws.bind(1, key("gone-too"), None);
        ws.focus = 1;
        assert_eq!(ws.clear_ended(&[key("gone"), key("gone-too")]), 2);
        assert_eq!(ws.windows().len(), 1);
        assert_eq!(ws.shown(0).unwrap().key, key("kept"));
        assert_eq!(ws.focus, 0);
        // The last window of a tab stays, empty.
        assert_eq!(ws.clear_ended(&[key("kept")]), 1);
        assert_eq!(ws.windows().len(), 1);
        assert!(ws.windows()[0].is_empty());
    }
}
