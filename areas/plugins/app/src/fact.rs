//! The first fact a plugin's page is told (ADR 0007): the session in focus.
//! The second, the theme, is in `look`.

use ahjo_terminals_contract::SessionList;
use serde::Serialize;

/// The session the focused terminal window shows, as a plugin's page hears
/// it in `window.ahjo.session`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    /// The node it is on.
    pub node: String,
    /// tmux's id (`$3`), which a tmux restart changes; `None` before the
    /// node has listed the session.
    pub id: Option<String>,
    /// What the `ahjo session` commands take: its name, or `user/name` on
    /// another user's tmux server. It lasts across a tmux restart.
    pub name: String,
}

/// The fact the session list gives: `None` while no window shows a session.
pub fn fact(list: &SessionList) -> Option<Fact> {
    let focused = list.focused.as_ref()?;
    let id = list
        .sessions
        .iter()
        .find(|s| {
            s.node == focused.node
                && s.name == focused.name
                && s.user.as_deref().unwrap_or("") == focused.user
        })
        .map(|s| s.id.clone());
    let name = if focused.user.is_empty() {
        focused.name.clone()
    } else {
        format!("{}/{}", focused.user, focused.name)
    };
    Some(Fact {
        node: focused.node.clone(),
        id,
        name,
    })
}

/// The script that tells a page `fact`: it sets `window.ahjo.session` and
/// raises an `ahjo-session` event on `window` with it as its detail.
pub fn told(fact: Option<&Fact>) -> String {
    let json = serde_json::to_string(&fact).expect("a fact is JSON");
    format!(
        "(() => {{ const session = {json}; window.ahjo = window.ahjo || {{}}; \
         window.ahjo.session = session; \
         window.dispatchEvent(new CustomEvent(\"ahjo-session\", {{ detail: session }})); }})();"
    )
}

/// What runs before the page's own scripts on every load: it tells the
/// app the page is ready to be told, once its document is read.
pub const READY_SCRIPT: &str = r#"(() => {
  const ready = () => window.ipc && window.ipc.postMessage("ahjo-plugin:ready");
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", ready);
  else ready();
})();"#;

/// The page's message when it is ready to be told.
pub const READY: &str = "ahjo-plugin:ready";

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_terminals_contract::{FocusedSession, Session};

    fn session(node: &str, user: Option<&str>, name: &str, id: &str) -> Session {
        Session {
            node: node.into(),
            user: user.map(str::to_string),
            name: name.into(),
            id: id.into(),
            ..Session::default()
        }
    }

    #[test]
    fn the_fact_names_the_focused_session_as_its_commands_take_it() {
        let mut list = SessionList {
            sessions: vec![
                session("n1", None, "totem", "$3"),
                session("n1", Some("alice"), "totem", "$1@alice"),
            ],
            focused: None,
        };
        assert_eq!(fact(&list), None);
        list.focused = Some(FocusedSession {
            node: "n1".into(),
            user: String::new(),
            name: "totem".into(),
        });
        assert_eq!(
            fact(&list),
            Some(Fact {
                node: "n1".into(),
                id: Some("$3".into()),
                name: "totem".into()
            })
        );
        list.focused = Some(FocusedSession {
            node: "n1".into(),
            user: "alice".into(),
            name: "totem".into(),
        });
        assert_eq!(fact(&list).unwrap().name, "alice/totem");
        assert_eq!(fact(&list).unwrap().id.as_deref(), Some("$1@alice"));
        // Not listed yet: no id.
        list.sessions.clear();
        assert_eq!(fact(&list).unwrap().id, None);
    }

    #[test]
    fn the_script_sets_the_session_and_raises_the_event() {
        let script = told(Some(&Fact {
            node: "n1".into(),
            id: Some("$3".into()),
            name: "a \"quoted\" </script>".into(),
        }));
        assert!(
            script.contains(
                r#"const session = {"node":"n1","id":"$3","name":"a \"quoted\" </script>"};"#
            ),
            "{script}"
        );
        assert!(script.contains("window.ahjo.session = session"));
        assert!(script.contains(r#"new CustomEvent("ahjo-session", { detail: session })"#));
        assert!(told(None).contains("const session = null;"));
    }
}
