use ahjo_relay_engine::{
    input_findings, relay_run_inputs, render_run_inputs, resolve_run_inputs, substitute_run_inputs,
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
