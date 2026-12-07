//! A seat's conversation as the step's panel tells it: how its folded
//! actions read, the runs of one tool in a row that fold into one line,
//! what one action took, and its change's lines.
use super::words;
use ahjo_relays_contract::{Action, Said};

/// How many uses of one tool in a row fold into one line.
pub const RUN_MIN: usize = 3;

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

/// The actions as lines: each run of one tool used `RUN_MIN` or more
/// times in a row is one line, `(first, count)`; any other action is a
/// line of its own, `(index, 1)`.
pub fn runs(actions: &[Action]) -> Vec<(usize, usize)> {
    let mut lines = vec![];
    let mut start = 0;
    while start < actions.len() {
        let tool = &actions[start].tool;
        let len = actions[start..]
            .iter()
            .take_while(|a| &a.tool == tool)
            .count();
        if len >= RUN_MIN {
            lines.push((start, len));
        } else {
            lines.extend((start..start + len).map(|i| (i, 1)));
        }
        start += len;
    }
    lines
}

/// A run of one tool as one line: the tool, how many times, and what it
/// acted on, each once (`Bash 11 times: heavy status, ps -eo …`).
pub fn run_line(run: &[Action]) -> String {
    let times: u32 = run.iter().map(|a| a.times).sum();
    let mut targets: Vec<&str> = vec![];
    for action in run {
        if !action.target.is_empty() && !targets.contains(&action.target.as_str()) {
            targets.push(&action.target);
        }
    }
    let tool = run.first().map(|a| a.tool.as_str()).unwrap_or("");
    if targets.is_empty() {
        format!("{tool} {times} times")
    } else {
        format!("{tool} {times} times: {}", targets.join(", "))
    }
}

/// One action's tool with how many times, when more than once.
pub fn tool_words(action: &Action) -> String {
    if action.times > 1 {
        format!("{} ×{}", action.tool, action.times)
    } else {
        action.tool.clone()
    }
}

/// What a line of a change does to the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Removed,
    Added,
    /// Where the change is in the file (`@@`).
    Place,
    Kept,
}

/// A change's line, by its mark.
pub fn change_of(line: &str) -> Change {
    if line.starts_with("@@") {
        Change::Place
    } else if line.starts_with('-') {
        Change::Removed
    } else if line.starts_with('+') {
        Change::Added
    } else {
        Change::Kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(tool: &str, target: &str, took_ms: u64, times: u32) -> Action {
        Action {
            at_ms: 0,
            tool: tool.into(),
            target: target.into(),
            path: String::new(),
            diff: String::new(),
            took_ms,
            queued_ms: 0,
            failed: false,
            times,
        }
    }

    #[test]
    fn folded_actions_count_their_repeats_and_say_a_long_time() {
        let said = Said {
            at_ms: 0,
            by: Default::default(),
            text: "Testing.".into(),
            actions: vec![
                action("Bash", "cargo test", 840_000, 2),
                action("Read", "a.rs", 10, 1),
            ],
        };
        assert_eq!(folded(&said), "3 actions · 14m");
        assert_eq!(tool_words(&said.actions[0]), "Bash ×2");
        assert_eq!(took(&said.actions[0]).as_deref(), Some("14m"));
        assert_eq!(took(&said.actions[1]), None);
    }

    #[test]
    fn three_uses_of_a_tool_in_a_row_fold_into_one_line() {
        let actions = [
            action("Read", "a", 0, 1),
            action("Read", "b", 0, 1),
            action("Bash", "heavy status", 0, 1),
            action("Bash", "ps", 0, 2),
            action("Bash", "heavy status", 0, 1),
            action("Edit", "a", 0, 1),
        ];
        assert_eq!(runs(&actions), [(0, 1), (1, 1), (2, 3), (5, 1)]);
        assert_eq!(run_line(&actions[2..5]), "Bash 4 times: heavy status, ps");
        assert_eq!(change_of("@@ -1 +1 @@"), Change::Place);
        assert_eq!(change_of("-old"), Change::Removed);
    }
}
