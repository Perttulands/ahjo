use ahjo_relay_engine::{
    input_findings, placed_run_inputs, relay_run_inputs, render_run_inputs, resolve_run_inputs,
    substitute_run_inputs, unrepeat_placed,
};
use ahjo_relay_model::{InputCard, Relay, RelayInput, RunInput};
use std::collections::BTreeMap;

#[test]
fn admission_reports_all_bad_values_and_keeps_text_verbatim() {
    let relay = Relay {
        slug: "delivery".into(),
        input_cards: vec![InputCard {
            id: "input".into(),
            inputs: vec![
                RelayInput {
                    name: "topic".into(),
                    required: true,
                    description: "What to explore".into(),
                    ..Default::default()
                },
                RelayInput {
                    name: "file".into(),
                    kind: ahjo_relay_model::PortKind::File,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    let supplied = BTreeMap::from([
        ("file".into(), "relative".into()),
        ("other".into(), "x".into()),
    ]);
    let findings = input_findings(&relay, &supplied);
    assert_eq!(
        findings.iter().map(|f| f.code.as_str()).collect::<Vec<_>>(),
        ["invalid_input", "missing_input", "unknown_input"]
    );
    assert!(findings.iter().all(|f| f.card_id == "input"));
    let supplied = BTreeMap::from([("topic".into(), "  hello\nworld  ".into())]);
    let resolved = resolve_run_inputs(&relay, &supplied);
    assert_eq!(
        render_run_inputs(&relay, &resolved),
        "topic:   hello\nworld  "
    );
}

#[test]
fn brief_and_substitution_follow_archon_escape_rules() {
    let relay = Relay::default();
    let declared = relay_run_inputs(&relay);
    let supplied = BTreeMap::from([("brief".into(), "  {issue}  ".into())]);
    let values = resolve_run_inputs(&relay, &supplied);
    assert_eq!(render_run_inputs(&relay, &values), "  {issue}  ");
    assert_eq!(
        substitute_run_inputs(
            "{brief} {issue} {{issue}} {{{brief}}} {unknown} {{Topic}}",
            &declared,
            &values,
            "owner/repo#1"
        ),
        "  {issue}   owner/repo#1 {issue} {{brief}} {unknown} {{Topic}}"
    );
    let declared = vec![RelayInput {
        name: "issue".into(),
        ..Default::default()
    }];
    assert_eq!(
        substitute_run_inputs("{issue}", &declared, &[], "owner/repo#1"),
        "(not supplied)"
    );
    let values = vec![RunInput {
        name: "issue".into(),
        kind: "text".into(),
        value: "chosen".into(),
    }];
    assert_eq!(
        substitute_run_inputs("{issue}", &declared, &values, "owner/repo#1"),
        "chosen"
    );
}

/// An input the goal places by `{name}` is not copied again into the
/// routed input: its line points to the goal, and the others stay
/// (ahjo-zxpf, Verified Change sent its change twice).
#[test]
fn an_input_the_goal_places_is_not_routed_again() {
    let declared = ["project", "change"]
        .map(|name| RelayInput {
            name: name.into(),
            ..Default::default()
        })
        .to_vec();
    let inputs = vec![
        RunInput {
            name: "project".into(),
            kind: "folder".into(),
            value: "/srv/ahjo".into(),
        },
        RunInput {
            name: "change".into(),
            kind: "text".into(),
            value: "Fix it.\nThen test it.".into(),
        },
    ];
    let routed = "project: /srv/ahjo\nchange: Fix it.\nThen test it.";
    let placed = placed_run_inputs("Do {change} in {{project}}.", &declared);
    assert_eq!(placed, ["change"]);
    assert_eq!(
        unrepeat_placed(routed, &placed, &inputs),
        "project: /srv/ahjo\nchange: see the goal above"
    );
    // Wrapped as a sent-back input, the line moves after `input: `.
    assert_eq!(
        unrepeat_placed(&format!("input: {routed}\n"), &placed, &inputs),
        "input: project: /srv/ahjo\nchange: see the goal above\n"
    );
    // A goal that places nothing leaves the routed input whole.
    let placed = placed_run_inputs("Do it.", &declared);
    assert_eq!(unrepeat_placed(routed, &placed, &inputs), routed);
}

/// A name that begins with a letter wider than a byte is passed over
/// where it stands inside a word, and replaced where it stands alone.
#[test]
fn an_input_named_in_any_letters_is_not_routed_again() {
    let inputs = vec![RunInput {
        name: "äiti".into(),
        kind: "text".into(),
        value: "Call her.".into(),
    }];
    let placed = vec!["äiti".to_owned()];
    assert_eq!(
        unrepeat_placed("xäiti: Call her.\näiti: Call her.", &placed, &inputs),
        "xäiti: Call her.\näiti: see the goal above"
    );
}
