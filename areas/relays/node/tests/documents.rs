use ahjo_node_kit::{Listing, cli};
use ahjo_relays_contract::{Layout, Relay};
use ahjo_testkit::{node::Node, sessions};
use serde_json::{Value, json};
use std::path::PathBuf;

const AREAS: &[Listing] = &[sessions::LISTING, ahjo_issue::LISTING, ahjo_relays::LISTING];

async fn cli_relay(node: &Node, args: &[&str]) -> Vec<u8> {
    let (exit, output) = cli_exit(node, args).await;
    assert_eq!(exit, 0, "{args:?}");
    output
}

/// `ahjo relay <args>` against `node`: its exit code and stdout.
async fn cli_exit(node: &Node, args: &[&str]) -> (i32, Vec<u8>) {
    let mut args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    args.extend(["--node".into(), format!("{}/", node.url())]);
    let mut output = Vec::new();
    let exit = cli::run_with_files(
        "relay",
        &args,
        &mut output,
        ahjo_relays::DOCUMENT_FILE_ARGUMENTS,
    )
    .await
    .unwrap();
    (exit, output)
}

fn relay_path(node: &Node, slug: &str) -> PathBuf {
    node.dir()
        .join("relays/relays")
        .join(format!("{slug}.relay.toml"))
}

async fn stored_layout(node: &Node, slug: &str) -> Layout {
    let response = node
        .call("layout_show", json!({"relay":slug}))
        .await
        .unwrap();
    serde_json::from_value(response["layout"].clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn document_commands_keep_bytes_and_reject_a_missing_or_stale_revision() {
    let node = Node::start(AREAS, "").await.unwrap();
    let example = cli_relay(&node, &["export", "--example", "write-and-review"]).await;
    assert_eq!(
        example,
        ahjo_relays_contract::example("write-and-review")
            .unwrap()
            .definition
            .as_bytes()
    );
    let source = String::from_utf8(example)
        .unwrap()
        .replace("slug = \"write-and-review\"", "slug = \"post\"");
    let file = node.dir().join("post document.toml");
    std::fs::write(&file, &source).unwrap();
    let applied: Value = serde_json::from_slice(
        &cli_relay(&node, &["apply", file.to_str().unwrap(), "--json"]).await,
    )
    .unwrap();
    assert_eq!(applied["relay"], "post");
    assert_eq!(applied["rev"], 1);
    assert_eq!(applied["valid"], true);
    assert_eq!(applied["assigned_ids"], json!([]));
    assert_eq!(applied["validation"]["errors"], json!([]));
    assert!(applied["next"].as_str().unwrap().contains("ahjo relay run"));
    // The answer says it is valid, in words too.
    let said =
        String::from_utf8(cli_relay(&node, &["apply", file.to_str().unwrap()]).await).unwrap();
    assert!(said.contains("valid: yes"), "{said}");
    // A dry run's next is the real apply of the same file.
    let preview: Value = serde_json::from_slice(
        &cli_relay(
            &node,
            &["apply", file.to_str().unwrap(), "--dry-run", "--json"],
        )
        .await,
    )
    .unwrap();
    let next = preview["next"].as_str().unwrap();
    assert!(next.starts_with("ahjo relay apply "), "{next}");
    assert!(next.ends_with(&format!(" '{}'", file.display())), "{next}");
    assert!(!next.contains("dry"), "{next}");
    let path = relay_path(&node, "post");
    assert_eq!(std::fs::read(&path).unwrap(), source.as_bytes());
    let model = Relay::parse(&source).unwrap();
    assert_eq!(model.id, "rel_example");
    assert_eq!(model.steps[0].seats[0].id, "seat_write");
    let layout = stored_layout(&node, "post").await;
    assert!(layout.cards.iter().any(|n| n.id == "step_write"));

    let exported = cli_relay(&node, &["export", "post"]).await;
    assert_eq!(exported, source.as_bytes());
    let json_export: Value =
        serde_json::from_slice(&cli_relay(&node, &["export", "post", "--json"]).await).unwrap();
    assert_eq!(json_export["rev"], 1);
    assert_eq!(json_export["step"][0]["seat"][0]["id"], "seat_write");
    assert!(json_export.get("input_card").is_some());
    assert!(json_export.get("document").is_none());
    std::fs::write(&file, &exported).unwrap();
    let unchanged: Value = serde_json::from_slice(
        &cli_relay(&node, &["apply", file.to_str().unwrap(), "--json"]).await,
    )
    .unwrap();
    assert_eq!(unchanged["rev"], 1);
    assert_eq!(std::fs::read(&path).unwrap(), exported);
    assert_eq!(stored_layout(&node, "post").await, layout);

    let new_source = source.replace(
        "title = \"Write and review\"",
        "title = \"A revised relay\"",
    );
    let updated = node
        .call("relay_apply", json!({"document":new_source}))
        .await
        .unwrap();
    assert_eq!(updated["rev"], 2);
    assert_eq!(updated["changed"]["changed"], json!(["rel_example"]));
    let current = std::fs::read(&path).unwrap();
    for (unversioned, said) in [
        (
            source.clone(),
            "post changed since: it is at rev 2 and the document at rev 1; export it again",
        ),
        (
            source.replace("rev = 1\n", ""),
            "post exists at rev 2 and the document gives none; add rev = 2, as ahjo relay export post gives it",
        ),
    ] {
        let error = node
            .call("relay_apply", json!({"document":unversioned}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "conflict");
        assert_eq!(error.message, said);
        assert_eq!(std::fs::read(&path).unwrap(), current);
    }
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_reports_assigned_ids_and_draft_errors_and_previews_without_writes() {
    let node = Node::start(AREAS, "").await.unwrap();
    let document = r#"schema = 9
slug = "draft"
title = "Sample draft"
step = [
    {title = "First draft", formation = "solo", input = [{label = "Brief"}]},
    {title = "First draft", formation = "solo"},
]
"#;
    let preview = node
        .call("relay_apply", json!({"document":document,"dry_run":true}))
        .await
        .unwrap();
    assert_eq!(preview["rev"], 1);
    assert_eq!(
        preview["assigned_ids"],
        json!([
            "rel_sample_draft",
            "step_first_draft",
            "port_brief",
            "step_first_draft_2"
        ])
    );
    assert!(
        !preview["validation"]["errors"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(preview["valid"], false);
    // Over MCP the apply is the same call: no placeholder to fill in.
    assert_eq!(preview["next"], "ahjo relay apply");
    let path = relay_path(&node, "draft");
    assert!(!path.exists());
    assert!(!node.dir().join("relays/layout/draft.layout.toml").exists());

    let applied = node
        .call("relay_apply", json!({"document":document}))
        .await
        .unwrap();
    assert_eq!(applied["assigned_ids"], preview["assigned_ids"]);
    assert_eq!(applied["validation"], preview["validation"]);
    let original = std::fs::read_to_string(&path).unwrap();
    let model = Relay::parse(&original).unwrap();
    assert_eq!(model.steps[0].inputs[0].id, "port_brief");
    assert_eq!(model.steps[0].id, "step_first_draft");
    assert_eq!(model.rev, 1);
    let placed = stored_layout(&node, "draft").await;
    assert_eq!(placed.cards.len(), 2);
    assert_ne!(
        (placed.cards[0].x, placed.cards[0].y),
        (placed.cards[1].x, placed.cards[1].y)
    );
    let add = format!("{original}\n[[end]]\ntitle = \"Unexpected end\"\n");
    let preview = node
        .call("relay_apply", json!({"document":add,"dry_run":true}))
        .await
        .unwrap();
    assert_eq!(preview["rev"], 2);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(stored_layout(&node, "draft").await, placed);

    node.call("relay_apply", json!({"document":add}))
        .await
        .unwrap();
    let layout = stored_layout(&node, "draft").await;
    assert!(placed.cards.iter().all(|old| layout.cards.contains(old)));
    assert!(layout.cards.iter().any(|n| n.id == "end_unexpected_end"));
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_keeps_a_card_while_any_comment_on_it_is_open() {
    let node = Node::start(AREAS, "").await.unwrap();
    let document = r#"schema = 9
id = "relay_notes"
slug = "noted"
title = "Noted"
[[end]]
id = "end_old"
title = "Old card"
"#;
    node.call("relay_apply", json!({"document":document}))
        .await
        .unwrap();
    async fn write(node: &Node, verb: &str, text: &str) -> String {
        let written = node
            .call(
                verb,
                json!({"relay":"noted","on":"end_old","author":"document-test","text":text}),
            )
            .await
            .unwrap();
        written["comment"]["id"].as_str().unwrap().to_owned()
    }
    // An annotation never holds a card back; each comment does until it
    // is resolved.
    write(&node, "relay_annotate", "Why this ending exists").await;
    let first = write(&node, "relay_comment", "Check this ending").await;
    let second = write(&node, "relay_comment", "And its outcome").await;
    let removal =
        "schema = 9\nid = \"relay_notes\"\nslug = \"noted\"\nrev = 1\ntitle = \"Noted\"\n";
    for open in [&first, &second] {
        let error = node
            .call("relay_apply", json!({"document":removal}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "conflict");
        assert!(
            error.message.contains(open.as_str()) && error.message.contains("end_old"),
            "{error:?}"
        );
        let saved = std::fs::read_to_string(relay_path(&node, "noted")).unwrap();
        assert_eq!(Relay::parse(&saved).unwrap().rev, 1);
        let layout = stored_layout(&node, "noted").await;
        assert!(layout.cards.iter().any(|n| n.id == "end_old"));
        node.call(
            "relay_resolve",
            json!({"relay":"noted","comment_id":open,"author":"document-test","text":"Answered"}),
        )
        .await
        .unwrap();
    }
    let applied = node
        .call("relay_apply", json!({"document":removal}))
        .await
        .unwrap();
    assert_eq!(applied["changed"]["removed"], json!(["end_old"]));
    assert_eq!(applied["rev"], 2);
    assert!(
        !stored_layout(&node, "noted")
            .await
            .cards
            .iter()
            .any(|n| n.id == "end_old")
    );
    node.stop().await;
}

/// A step's seat and port take comments of their own, named as
/// `Step:Seat` or `Step:Port`; the step's show carries them, and apply keeps
/// a seat while a comment on it is open.
#[tokio::test(flavor = "multi_thread")]
async fn a_seat_or_port_takes_comments_and_stays_while_one_is_open() {
    let node = Node::start(AREAS, "").await.unwrap();
    let document = r#"schema = 9
id = "relay_parts"
slug = "parts"
title = "Parts"
[[step]]
id = "step_plan"
title = "Plan"
formation = "solo"
[[step.input]]
id = "port_in"
label = "Brief"
[[step.output]]
id = "port_out"
label = "Plan"
[[step.seat]]
id = "seat_plan"
label = "Planner"
"#;
    node.call("relay_apply", json!({"document":document}))
        .await
        .unwrap();
    let comment = |on: &str| {
        node.call(
            "relay_comment",
            json!({"relay":"parts","on":on,"author":"document-test","text":"Look here"}),
        )
    };
    let seat = comment("Plan:Planner").await.unwrap();
    assert_eq!(seat["comment"]["on"], "step_plan:seat_plan");
    let port = comment("step_plan:port_out").await.unwrap();
    assert_eq!(port["comment"]["on"], "step_plan:port_out");
    for (on, code) in [
        ("Plan:Nobody", "not_found"),
        ("Nowhere:Planner", "not_found"),
    ] {
        assert_eq!(comment(on).await.unwrap_err().code, code, "{on}");
    }
    let shown = node
        .call("relay_show", json!({"relay":"parts"}))
        .await
        .unwrap();
    let parts: Vec<_> = (shown["steps"][0]["comments"].as_array().unwrap().iter())
        .map(|c| c["part"].as_str().unwrap())
        .collect();
    assert_eq!(parts, ["seat_plan", "port_out"]);
    assert_eq!(shown["open_comments"], 2);

    // Without its seat, the step would lose the comment on it.
    let without = document
        .replace(
            "[[step.seat]]\nid = \"seat_plan\"\nlabel = \"Planner\"\n",
            "",
        )
        .replace("slug = \"parts\"\n", "slug = \"parts\"\nrev = 1\n");
    let refused = node
        .call("relay_apply", json!({"document":without}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "conflict");
    assert!(
        refused.message.contains("step_plan:seat_plan"),
        "{refused:?}"
    );
    let seat_id = seat["comment"]["id"].as_str().unwrap();
    node.call(
        "relay_resolve",
        json!({"relay":"parts","comment_id":seat_id,"author":"document-test","text":"Kept as is"}),
    )
    .await
    .unwrap();
    node.call("relay_apply", json!({"document":without}))
        .await
        .unwrap();
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repeat_port_labels_can_be_wired_by_exact_id() {
    let node = Node::start(AREAS, "").await.unwrap();
    let document = r#"schema = 9
slug = "ports"
input_card = [{ id = "start", title = "Start" }]
step = [
    { id = "merge", title = "Merge", formation = "solo", input = [
        { id = "first", label = "Input" },
        { id = "second", label = "Input" },
    ] },
]
"#;
    node.call("relay_apply", json!({"document":document}))
        .await
        .unwrap();
    let shown = node
        .call("relay_show", json!({"relay":"ports","full":true}))
        .await
        .unwrap();
    let inputs = &shown["relay"]["step"][0]["input"];
    assert_eq!(inputs[0]["label"], inputs[1]["label"]);
    assert_eq!(inputs[0]["id"], "first");
    assert_eq!(inputs[1]["id"], "second");
    let edit = node.call(
        "relay_edit",
        json!({"relay":"ports","rev":shown["relay"]["rev"],"changes":[{"create_wire":{"from":"start:out","to":"merge:second"}}]}),
    ).await.unwrap();
    assert_eq!(edit["relay"]["wire"][0]["to"], "merge:second");
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn apply_refuses_unknown_vocabulary_and_keeps_saved_ultra() {
    let node = Node::start(AREAS, "").await.unwrap();
    let source = r#"schema = 9
slug = "effort"
rev = 0

[[step]]
formation = "solo"

[[step.seat]]
harness = "openai-codex"
effort = "ultra"
"#;
    let invalid = source.replace("solo", "combined");
    let error = node
        .call("relay_apply", json!({"document": invalid}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid_definition_source");
    for word in ["formation", "combined", "solo", "peer", "orchestrated"] {
        assert!(error.message.contains(word), "{error}");
    }
    assert!(!relay_path(&node, "effort").exists());

    node.call("relay_apply", json!({"document": source}))
        .await
        .unwrap();
    let stored = std::fs::read_to_string(relay_path(&node, "effort")).unwrap();
    assert!(stored.contains("effort = \"ultra\""));
    let exported = node
        .call("relay_export", json!({"relay": "effort"}))
        .await
        .unwrap();
    assert_eq!(exported["document"], stored);
    let before = Relay::parse(&stored).unwrap();
    assert_eq!(before.schema, 9);
    assert_eq!(
        before.steps[0].seats[0].effort,
        ahjo_relays_contract::Effort::Ultra
    );
    node.call("relay_apply", json!({"document": stored}))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(relay_path(&node, "effort")).unwrap(),
        stored
    );
    node.stop().await;
}

/// An apply answers valid as relay validate does: a relay with no errors
/// that cannot run (an unwired Input card) is not valid, its next is its
/// export, the text says no, and the command line exits 1 after saying it.
#[tokio::test(flavor = "multi_thread")]
async fn an_apply_that_cannot_run_is_not_valid_and_exits_1() {
    let node = Node::start(AREAS, "").await.unwrap();
    let file = node.dir().join("unwired.toml");
    std::fs::write(
        &file,
        "schema = 9\nslug = \"unwired\"\ntitle = \"Unwired\"\n[[input_card]]\ntitle = \"Start\"\n",
    )
    .unwrap();
    let file = file.to_str().unwrap();
    // A dry run says so in words, and names the apply of the same file.
    let (exit, said) = cli_exit(&node, &["apply", file, "--dry-run"]).await;
    let said = String::from_utf8(said).unwrap();
    assert_eq!(exit, 1, "{said}");
    assert!(said.contains("valid: no"), "{said}");
    assert!(
        said.lines()
            .any(|line| line.starts_with("next: ahjo relay apply ") && line.ends_with(file)),
        "{said}"
    );
    let (exit, said) = cli_exit(&node, &["apply", file, "--json"]).await;
    let applied: Value = serde_json::from_slice(&said).unwrap();
    assert_eq!(exit, 1, "{applied}");
    assert_eq!(applied["validation"]["errors"], json!([]), "{applied}");
    assert_eq!(applied["valid"], false);
    let next = applied["next"].as_str().unwrap();
    assert!(
        next.starts_with("ahjo relay export ") && next.ends_with(" unwired"),
        "{next}"
    );
    let validated = node
        .call("relay_validate", json!({"relay":"unwired"}))
        .await
        .unwrap();
    assert_eq!(validated["valid"], applied["valid"]);
    // Saved all the same, as a draft.
    assert!(relay_path(&node, "unwired").exists());
    node.stop().await;
}
