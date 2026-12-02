use ahjo_relay_engine::{Harnesses, Store, run_admission, validate};
use ahjo_relay_model::{Code, Relay};
use std::collections::BTreeMap;

fn gated() -> Relay {
    Relay::parse(include_str!(
        "../../../areas/relays/app/tests/fixtures/gated.relay.toml"
    ))
    .unwrap()
}
#[test]
fn reports_unsupported_capabilities_on_the_nodes_and_refuses_admission() {
    let root = ahjo_testkit::fresh_dir("unsupported-validation").join("relays");
    let store = Store::new(&root);
    let mut relay = gated();
    let solo = validate(&relay, &store.saved_agents(), &Harnesses::default());
    assert!(
        !solo
            .errors
            .iter()
            .any(|f| matches!(f.code, Code::UnsupportedStep | Code::UnsupportedUserChannel))
    );
    let step = &mut relay.steps[0];
    step.formation = ahjo_relay_model::Formation::Peer;
    let mut seat = step.seats[0].clone();
    seat.id = "second".into();
    step.seats.push(seat);
    relay.input_cards[0].user_channel = ahjo_relay_model::UserChannel::Session;
    let report = validate(&relay, &store.saved_agents(), &Harnesses::default());
    assert!(report.errors.iter().any(|f| f.code == Code::UnsupportedStep
        && f.card_id == relay.steps[0].id
        && f.message.contains("not supported")));
    assert!(
        report
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedUserChannel
                && f.card_id == relay.gates[0].id
                && f.message.contains("not supported"))
    );
    let admitted = run_admission(
        &relay,
        &store.saved_agents(),
        &Harnesses::default(),
        &relay.input_cards[0].id,
        false,
        &BTreeMap::new(),
    );
    assert!(
        admitted
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedStep)
    );
    assert!(
        admitted
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedUserChannel)
    );
    relay.input_cards[0].user_channel = ahjo_relay_model::UserChannel::Unset;
    relay.steps[0].formation = ahjo_relay_model::Formation::Orchestrated;
    relay.steps[0].seats[0].lead = true;
    let report = validate(&relay, &store.saved_agents(), &Harnesses::default());
    assert!(!report.errors.iter().any(|f| matches!(
        f.code,
        Code::UnsupportedStep | Code::UnsupportedUserChannel | Code::OrchestratedLead
    )));
    relay.input_cards[0].user_channel = ahjo_relay_model::UserChannel::Session;
    relay.wires.clear();
    let report = validate(&relay, &store.saved_agents(), &Harnesses::default());
    assert!(
        !report
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedUserChannel),
        "an unreachable user gate does not use this channel"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn legacy_relays_can_be_repaired_without_allowing_unrelated_saves() {
    use ahjo_relay_model::{InputCardUpdate, Precondition, RelayChange};
    let root = ahjo_testkit::fresh_dir("unsupported-repair").join("relays");
    let folder = root.join("relays");
    std::fs::create_dir_all(&folder).unwrap();
    let source = include_str!("../../../areas/relays/app/tests/fixtures/gated.relay.toml")
        .replace("formation = \"solo\"", "formation = \"peer\"")
        .replace(
            "id = \"inp_start\"",
            "id = \"inp_start\"\nuser_channel = \"session\"",
        );
    std::fs::write(folder.join("gated.relay.toml"), source).unwrap();
    let store = Store::new(&root);
    let current = store.relay_edit("gated").unwrap();
    let findings = validate(&current.relay, &store.saved_agents(), &Harnesses::default());
    assert!(
        findings
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedStep)
    );
    assert!(
        findings
            .errors
            .iter()
            .any(|f| f.code == Code::UnsupportedUserChannel)
    );
    let pre = |edit: &ahjo_relay_model::Edit| Precondition {
        rev: edit.relay.rev,
        etag: edit.etag.clone(),
    };
    let denied = store
        .patch(
            "gated",
            pre(&current),
            RelayChange::Title("Unrelated".into()),
            "",
        )
        .unwrap_err();
    assert_eq!(denied.code, "unsupported_step");
    assert_eq!(store.relay_edit("gated").unwrap().etag, current.etag);
    let card = current.relay.input_cards[0].id.clone();
    let step = current.relay.steps[0].id.clone();
    let repaired = store
        .patch(
            "gated",
            pre(&current),
            RelayChange::UpdateInputCard(InputCardUpdate {
                id: card,
                user_channel: Some(ahjo_relay_model::UserChannel::Notify),
                ..Default::default()
            }),
            "",
        )
        .unwrap();
    let repaired = store
        .patch(
            "gated",
            pre(&repaired),
            RelayChange::SetStepFormation {
                id: step,
                formation: ahjo_relay_model::Formation::Solo,
                keep_seat_id: "".into(),
                seats: None,
            },
            "",
        )
        .unwrap();
    assert_eq!(
        repaired.relay.steps[0].formation,
        ahjo_relay_model::Formation::Solo
    );
    store
        .patch(
            "gated",
            pre(&repaired),
            RelayChange::Title("Repaired".into()),
            "",
        )
        .unwrap();
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

fn lab(setup: &ahjo_node_kit::Setup) -> anyhow::Result<ahjo_node_kit::Built> {
    ahjo_relays::build_with_executor(setup, Some(Box::new(ahjo_relay_engine::LabExecutor)))
}
const LAB: ahjo_node_kit::Listing = ahjo_node_kit::Listing {
    build: &lab,
    ..ahjo_relays::LISTING
};
#[tokio::test(flavor = "multi_thread")]
async fn cli_refuses_to_save_unsupported_step_and_channel() {
    use ahjo_testkit::{node::Node, sessions};
    use serde_json::json;
    let node = Node::start(&[sessions::LISTING, ahjo_issue::LISTING, LAB], "")
        .await
        .unwrap();
    let folder = node.dir().join("relays/relays");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("gated.relay.toml"),
        include_str!("../../../areas/relays/app/tests/fixtures/gated.relay.toml"),
    )
    .unwrap();
    let before = std::fs::read(folder.join("gated.relay.toml")).unwrap();
    for (operation, code) in [
        (
            json!({"create_step":{"formation":"peer"}}),
            "unsupported_step",
        ),
        (
            json!({"update_input_card":{"id":"inp_start","user_channel":"session"}}),
            "unsupported_user_channel",
        ),
    ] {
        let mut output = Vec::new();
        let args = vec![
            "edit".into(),
            "gated".into(),
            "--rev".into(),
            "1".into(),
            "--changes".into(),
            operation.to_string(),
            "--node".into(),
            format!("{}/", node.url()),
        ];
        assert_eq!(
            ahjo_node_kit::cli::run("relay", &args, &mut output)
                .await
                .unwrap(),
            1
        );
        let error = node
            .call(
                "relay_edit",
                json!({"relay":"gated","rev":1,"changes":[operation]}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, code);
        assert!(error.message.contains("not supported"));
    }
    assert_eq!(
        std::fs::read(folder.join("gated.relay.toml")).unwrap(),
        before
    );
    node.stop().await;
}
