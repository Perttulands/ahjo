//! A seat's conversation as the step's panel tells it: when each thing was
//! said, how its folded actions read, and what one action took.
use super::words;
use ahjo_relays_contract::{Action, Said};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// An RFC 3339 time as Unix ms, for the kit's clock.
pub fn ms(at: &str) -> Option<u64> {
    let at = OffsetDateTime::parse(at, &Rfc3339).ok()?;
    u64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

/// How long an action took, when it is worth saying: a second or more.
pub fn took(action: &Action) -> Option<String> {
    (action.took_ms >= 1000).then(|| words::span((action.took_ms / 1000) as i64))
}

/// A folded line of actions: how many, and how long they took together
/// when that is a minute or more (`12 actions · 14m 3s`).
pub fn folded(said: &Said) -> String {
    let count: u32 = said.actions.iter().map(|a| a.times).sum();
    let what = if count == 1 {
        "1 action".to_owned()
    } else {
        format!("{count} actions")
    };
    let took: u64 = said.actions.iter().map(|a| a.took_ms).sum();
    if took >= 60_000 {
        format!("{what} · {}", words::span((took / 1000) as i64))
    } else {
        what
    }
}

/// One action in words: the tool, what it acted on, and how many times.
pub fn action_line(action: &Action) -> String {
    let mut line = action.tool.clone();
    if !action.target.is_empty() {
        line.push(' ');
        line.push_str(&action.target);
    }
    if action.times > 1 {
        line.push_str(&format!(" ×{}", action.times));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(tool: &str, target: &str, took_ms: u64, times: u32) -> Action {
        Action {
            at: "2026-12-01T10:00:00Z".into(),
            tool: tool.into(),
            target: target.into(),
            took_ms,
            failed: false,
            times,
        }
    }

    #[test]
    fn folded_actions_count_their_repeats_and_say_a_long_time() {
        let said = Said {
            at: "2026-12-01T10:00:00Z".into(),
            by: "agent".into(),
            text: "Testing.".into(),
            actions: vec![
                action("Bash", "cargo test", 840_000, 2),
                action("Read", "a.rs", 10, 1),
            ],
        };
        assert_eq!(folded(&said), "3 actions · 14m");
        assert_eq!(action_line(&said.actions[0]), "Bash cargo test ×2");
        assert_eq!(took(&said.actions[0]).as_deref(), Some("14m"));
        assert_eq!(took(&said.actions[1]), None);
        assert_eq!(ms("1970-01-01T00:00:01.5Z"), Some(1500));
    }
}
