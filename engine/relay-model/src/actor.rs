//! Who did something, as a relay, its comments, a saved agent's track record
//! and a run's records name them: the user, or an agent by name.

/// The user, wherever a record names who acted.
pub const USER: &str = "user";

/// Whether `actor` is the user.
pub fn is_user(actor: &str) -> bool {
    actor == USER
}

/// Who a command says acted: [`USER`] for the user, an agent as `agent:<name>`
/// or a bare name, and `agent:ahjo` when it names nobody.
pub fn actor_from(given: &str) -> String {
    match given.trim() {
        "" => "agent:ahjo".into(),
        name if is_user(name) || name.starts_with("agent:") => name.into(),
        name => format!("agent:{name}"),
    }
}

/// [`USER`], or `agent:` then a letter or digit and letters, digits or `._@-`.
pub fn valid_actor(actor: &str) -> bool {
    if is_user(actor) {
        return true;
    }
    let Some(name) = actor.strip_prefix("agent:") else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "._@-".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_and_named_agents_are_actors() {
        assert!(valid_actor("user"));
        assert!(valid_actor("agent:claude-7"));
        for not in ["", "agent:", "agent:-x", "human:ui", "user:you", "writer"] {
            assert!(!valid_actor(not), "{not}");
        }
        assert_eq!(actor_from(" user "), "user");
        assert_eq!(actor_from("writer"), "agent:writer");
        assert_eq!(actor_from(""), "agent:ahjo");
        assert!(is_user("user"));
        assert!(!is_user("agent:user"));
    }
}
