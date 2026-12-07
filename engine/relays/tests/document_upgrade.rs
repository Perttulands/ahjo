//! Old relay files are upgraded in place, with the original kept until saved.
use ahjo_relay_engine::Store;
use ahjo_relay_model::{
    CommentKind, CommentPatch, LayoutCard, LayoutPatch, Precondition, RelayChange,
};
use std::path::Path;

const RELAY: &str = r#"# A comment the author wrote
schema = 1
id = "msn_old"
slug = "old"
title = "Old"
rev = 3
updatedBy = "agent:alice" # keep this

[[inputCard]]
id = "inp_start"
title = "Start"
humanChannel = "notify"
inputHint = "The inputCard text is a value"

[[formation]]
id = "fmn_work"
type = "solo"
title = "Work"
[[formation.slot]]
id = "seat_work"
label = "Worker"
agentId = "writer"

[[gate]]
id = "gate_review"
title = "Review"
kinds = ["human", "formation"]
checkVersion = "1"
checkValue = "hello"

[[end]]
id = "end_done"
title = "Done"
outcome = "done"

[[limit]]
id = "lim_work"
title = "Limit"
target = "fmn_work"
rounds = 2
warnSeconds = 10
whenSpent = "fail"

[[connection]]
id = "wire_first"
from = "inp_start:out"
to = "fmn_work:in"
"#;
const LAYOUT: &str = r#"schema = 1
missionId = "msn_old"
missionRev = 3
updatedAt = "2026-01-01T00:00:00Z"
[[node]]
id = "fmn_work"
x = 42
y = 90
[[edge]]
id = "edge"
lane = "top"
"#;
const NOTES: &str = r#"schema = 2
missionId = "msn_old"
rev = 1
updatedAt = "2026-01-01T00:00:00Z"
updatedBy = "human:alice"
[[entry]]
id = "note_one"
target = "fmn_work"
author = "human:alice"
createdAt = "2026-01-01T00:00:00Z"
text = "Keep inputCard unchanged in this text"
"#;

fn fixture() -> (std::path::PathBuf, Store) {
    let root = ahjo_testkit::fresh_dir("document-upgrade").join("relays");
    for (dir, name, text) in [
        ("relays", "old.relay.toml", RELAY),
        ("layout", "old.layout.toml", LAYOUT),
        // Where the node's upgrade leaves a notes file (state_upgrade).
        ("comments", "old.comments.toml", NOTES),
    ] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
        std::fs::write(root.join(dir).join(name), text).unwrap();
    }
    (root.clone(), Store::new(root))
}

fn backup(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    name.into()
}

#[test]
fn the_user_and_their_gates_are_named_user_from_schema_8() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let saved = r#"schema = 7
id = "msn_old"
slug = "old"
title = "Old"
rev = 3
updated_by = "human:ui" # who saved it

[[gate]]
id = "gate_review"
title = "Review"
kinds = ["code", "human"] # both
"#;
    std::fs::write(&path, saved).unwrap();
    let relay = store.read_relay("old").unwrap();
    assert_eq!(relay.updated_by, "user");
    assert_eq!(
        relay.gates[0].kinds,
        [
            ahjo_relay_model::GateKind::Code,
            ahjo_relay_model::GateKind::User
        ]
    );
    let upgraded = std::fs::read_to_string(&path).unwrap();
    assert!(
        upgraded.contains("updated_by = \"user\" # who saved it"),
        "{upgraded}"
    );
    assert!(
        upgraded.contains("kinds = [\"code\", \"user\"] # both"),
        "{upgraded}"
    );
}

#[test]
fn an_input_cards_channel_is_the_user_channel_from_schema_9_once() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let saved = r#"schema = 8
id = "msn_old"
slug = "old"
title = "Old"
rev = 3

[[input_card]]
id = "inp_start"
title = "Start"
human_channel = "session" # ask in its session
"#;
    std::fs::write(&path, saved).unwrap();
    let relay = store.read_relay("old").unwrap();
    assert_eq!(relay.schema, 9);
    assert_eq!(
        relay.input_cards[0].user_channel,
        ahjo_relay_model::UserChannel::Session
    );
    let upgraded = std::fs::read_to_string(&path).unwrap();
    assert!(
        upgraded.contains("user_channel = \"session\" # ask in its session"),
        "{upgraded}"
    );
    assert!(!upgraded.contains("human"), "{upgraded}");
    store.read_relay("old").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), upgraded);

    let both = saved.replace(
        "human_channel = \"session\"",
        "human_channel = \"session\"\nuser_channel = \"notify\"",
    );
    std::fs::write(&path, &both).unwrap();
    assert_eq!(
        store.read_relay("old").unwrap_err().code,
        "invalid_definition_source"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), both);
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn removes_obsolete_fresh_setting_from_saved_relays() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let saved = r#"schema = 5
id = "msn_old"
slug = "old"
title = "Old"
rev = 3

[[step]]
id = "fmn_work"
formation = "solo"
title = "Work" # preserved
fresh = true
"#;
    std::fs::write(&path, saved).unwrap();
    let relay = store.relay_edit("old").unwrap();
    assert_eq!(relay.relay.steps[0].title, "Work");
    let upgraded = std::fs::read_to_string(&path).unwrap();
    assert!(!upgraded.contains("fresh"));
    assert!(upgraded.contains("# preserved"));
    assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), saved);
    store.relay_edit("old").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), upgraded);
}

#[test]
fn old_documents_keep_data_comments_and_backups_until_their_next_save() {
    let (root, store) = fixture();
    let relay_path = root.join("relays/old.relay.toml");
    let layout_path = root.join("layout/old.layout.toml");
    let notes_path = root.join("comments/old.comments.toml");
    let relay = store.relay_edit("old").unwrap();
    let layout = store.layout_edit("old").unwrap();
    let notes = store.comments_edit("old").unwrap();
    assert_eq!(relay.relay.schema, 9);
    assert_eq!(
        relay.relay.input_cards[0].input_hint,
        "The inputCard text is a value"
    );
    assert_eq!(
        relay.relay.input_cards[0].user_channel,
        ahjo_relay_model::UserChannel::Notify
    );
    assert_eq!(relay.relay.steps[0].seats[0].agent, "writer");
    assert_eq!(relay.relay.gates[0].check_value, "hello");
    assert_eq!(
        relay.relay.gates[0].kinds,
        [
            ahjo_relay_model::GateKind::User,
            ahjo_relay_model::GateKind::Judge
        ]
    );
    assert_eq!(relay.relay.limits[0].warn_seconds, Some(10));
    assert_eq!(layout.layout.schema, 5);
    assert_eq!(layout.layout.cards[0].x, 42);
    // A wire's lane was under `[[edge]]` until layout schema 5.
    assert_eq!(
        (
            layout.layout.wires[0].id.as_str(),
            layout.layout.wires[0].lane.as_str()
        ),
        ("edge", "top")
    );
    assert_eq!(relay.relay.updated_by, "agent:alice");
    assert_eq!(notes.comments.schema, 6);
    assert_eq!(notes.comments.updated_by, "user");
    let comment = &notes.comments.comments[0];
    assert_eq!(comment.replies[0].author, "user");
    assert_eq!(
        (comment.kind, comment.on.as_str()),
        (CommentKind::Change, "fmn_work")
    );
    assert_eq!(
        comment.replies[0].text,
        "Keep inputCard unchanged in this text"
    );
    for (path, original) in [
        (&relay_path, RELAY),
        (&layout_path, LAYOUT),
        (&notes_path, NOTES),
    ] {
        assert_eq!(std::fs::read_to_string(backup(path)).unwrap(), original);
    }
    let migrated = std::fs::read_to_string(&relay_path).unwrap();
    assert!(
        migrated.contains("# A comment the author wrote"),
        "{migrated}"
    );
    assert!(migrated.contains("# keep this"), "{migrated}");

    let stale = store
        .patch(
            "old",
            Precondition {
                rev: 2,
                etag: relay.etag.clone(),
            },
            RelayChange::Title("stale".into()),
            "agent:test",
        )
        .unwrap_err();
    assert_eq!(stale.code, "conflict");
    assert!(backup(&relay_path).exists());

    store
        .patch(
            "old",
            Precondition {
                rev: relay.relay.rev,
                etag: relay.etag,
            },
            RelayChange::Title("Changed".into()),
            "agent:test",
        )
        .unwrap();
    assert!(!backup(&relay_path).exists());
    assert!(backup(&layout_path).exists());
    assert!(backup(&notes_path).exists());
    store
        .patch_layout(
            "old",
            &layout.etag,
            LayoutPatch::Cards(vec![LayoutCard {
                id: "fmn_work".into(),
                x: 100,
                y: 200,
            }]),
        )
        .unwrap();
    assert!(!backup(&layout_path).exists());
    store
        .patch_comments(
            "old",
            &notes.etag,
            CommentPatch::Add {
                kind: CommentKind::Change,
                on: "relay".into(),
                by: "agent:test".into(),
                text: "Answer".into(),
            },
        )
        .unwrap();
    assert!(!backup(&notes_path).exists());
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn second_upgrade_keeps_the_original_schema_one_backup() {
    use sha2::{Digest, Sha256};
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let schema_two = r#"# An original comment
schema = 2
id = "msn_old"
slug = "old"
title = "formation is the topic"
rev = 3
input_card = [{ id = "inp_start", title = "formation" }]
formation = [{ id = "fmn_work", type = "solo", title = "formation", brief = { goal = "formation" } }]
gate = [{ id = "gate_review", kinds = ["human", "formation"], criterion = "formation" }]
end = [{ id = "end_done", outcome = "done" }]
connection = [{ id = "edge", from = "fmn_work:out", to = "end_done:in" }]
"#;
    std::fs::write(&path, schema_two).unwrap();
    std::fs::write(backup(&path), RELAY).unwrap();
    let mut marker = backup(&path).into_os_string();
    marker.push(".ahjo-migration");
    std::fs::write(&marker, hex::encode(Sha256::digest(RELAY.as_bytes()))).unwrap();

    let relay = store.relay_edit("old").unwrap();
    assert_eq!(relay.relay.schema, 9);
    assert_eq!(relay.relay.steps[0].id, "fmn_work");
    assert_eq!(
        relay.relay.steps[0].formation,
        ahjo_relay_model::Formation::Solo
    );
    assert_eq!(relay.relay.steps[0].title, "formation");
    assert_eq!(
        relay.relay.steps[0].brief.as_ref().unwrap().goal,
        "formation"
    );
    assert_eq!(
        relay.relay.gates[0].kinds,
        [
            ahjo_relay_model::GateKind::User,
            ahjo_relay_model::GateKind::Judge
        ]
    );
    assert_eq!(relay.relay.gates[0].criterion, "formation");
    assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), RELAY);
    let migrated = std::fs::read_to_string(&path).unwrap();
    assert!(migrated.contains("# An original comment"), "{migrated}");
    assert!(migrated.contains("step ="), "{migrated}");

    store
        .patch(
            "old",
            Precondition {
                rev: relay.relay.rev,
                etag: relay.etag,
            },
            RelayChange::Title("Saved".into()),
            "agent:test",
        )
        .unwrap();
    assert!(!backup(&path).exists());
    assert!(!std::path::Path::new(&marker).exists());
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn concurrent_readers_upgrade_once_and_keep_the_original_backup() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..8 {
            let store = store.clone();
            let barrier = barrier.clone();
            workers.push(scope.spawn(move || {
                barrier.wait();
                store.read_relay("old").unwrap()
            }));
        }
        for worker in workers {
            let relay = worker.join().unwrap();
            assert_eq!(relay.schema, 9);
            assert_eq!(relay.id, "msn_old");
        }
    });
    assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), RELAY);
    assert!(
        std::fs::read_to_string(path)
            .unwrap()
            .contains("schema = 9")
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn invalid_or_ambiguous_old_data_never_overwrites_the_original() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let original = RELAY.replace(
        "humanChannel = \"notify\"",
        "humanChannel = \"notify\"\nhuman_channel = \"session\"",
    );
    std::fs::write(&path, &original).unwrap();
    let error = store.read_relay("old").unwrap_err();
    assert_eq!(error.code, "invalid_definition_source");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(!backup(&path).exists());

    let original = RELAY.replace("humanChannel = \"notify\"", "unknownField = \"lost\"");
    std::fs::write(&path, &original).unwrap();
    assert_eq!(
        store.read_relay("old").unwrap_err().code,
        "invalid_definition_source"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(!backup(&path).exists());
    let original = RELAY.replace(
        r#"kinds = ["human", "formation"]"#,
        r#"kinds = ["human", "formation", "step"]"#,
    );
    std::fs::write(&path, &original).unwrap();
    assert_eq!(
        store.read_relay("old").unwrap_err().code,
        "invalid_definition_source"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(!backup(&path).exists());
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn an_existing_different_backup_is_never_overwritten() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    std::fs::write(backup(&path), "someone else's backup").unwrap();
    let error = store.read_relay("old").unwrap_err();
    assert_eq!(error.code, "conflict");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), RELAY);
    assert_eq!(
        std::fs::read_to_string(backup(&path)).unwrap(),
        "someone else's backup"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn a_preexisting_unrelated_backup_survives_normal_saves() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let relay = store.relay_edit("old").unwrap();
    store
        .patch(
            "old",
            Precondition {
                rev: relay.relay.rev,
                etag: relay.etag,
            },
            RelayChange::Title("Saved".into()),
            "agent:test",
        )
        .unwrap();
    std::fs::write(backup(&path), "personal backup").unwrap();
    let current = store.relay_edit("old").unwrap();
    store
        .patch(
            "old",
            Precondition {
                rev: current.relay.rev,
                etag: current.etag,
            },
            RelayChange::Title("Saved again".into()),
            "agent:test",
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(backup(&path)).unwrap(),
        "personal backup"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[cfg(unix)]
#[test]
fn symlinked_documents_keep_the_link_and_backup_beside_the_target() {
    use std::os::unix::fs::symlink;
    let (root, store) = fixture();
    let link = root.join("relays/old.relay.toml");
    let target = root.join("outside.relay.toml");
    std::fs::rename(&link, &target).unwrap();
    symlink(&target, &link).unwrap();
    let relay = store.relay_edit("old").unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(backup(&target)).unwrap(), RELAY);
    store
        .patch(
            "old",
            Precondition {
                rev: relay.relay.rev,
                etag: relay.etag,
            },
            RelayChange::Title("Linked".into()),
            "agent:test",
        )
        .unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!backup(&target).exists());
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn old_staffing_keeps_only_settings_that_differ_from_the_agent() {
    use ahjo_relay_model::{
        Effort, HARNESS_DEFAULT_MODEL, Harness, SAVED_AGENT_SCHEMA, SavedAgent,
    };

    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    store
        .saved_agents()
        .create(SavedAgent {
            schema: SAVED_AGENT_SCHEMA,
            id: "writer".into(),
            name: "Writer".into(),
            instructions: "Keep the evidence.".into(),
            harness: Harness::OpenAiCodex,
            model: "gpt-6".into(),
            effort: Effort::Ultra,
            ..SavedAgent::default()
        })
        .unwrap();
    let old = r#"schema = 3
id = "msn_old"
slug = "old"
title = "Old"
rev = 3

[[step]]
id = "fmn_work"
title = "Write"
formation = "peer"

[[step.slot]]
id = "original"
label = "Writer"
agent = "ignored-name"
agent_id = "writer"
harness = "openai-codex"
model = "gpt-6"
effort = "ultra"

[[step.slot]]
id = "override"
label = "Reviewer"
agent = "ignored-reviewer"
agent_id = "writer"
harness = "openai-codex"
model = ""
effort = "high"
"#;
    std::fs::write(&path, old).unwrap();

    let relay = store.read_relay("old").unwrap();
    let step = &relay.steps[0];
    let inherited = &step.seats[0];
    assert_eq!(inherited.id, "original");
    assert_eq!(inherited.agent, "writer");
    assert!(inherited.harness.is_unset());
    assert!(inherited.model.is_empty());
    assert!(inherited.effort.is_unset());
    let changed = &step.seats[1];
    assert_eq!(changed.id, "override");
    assert_eq!(changed.agent, "writer");
    assert!(changed.harness.is_unset());
    assert_eq!(changed.model, HARNESS_DEFAULT_MODEL);
    assert_eq!(changed.effort, Effort::High);

    let updated = std::fs::read_to_string(&path).unwrap();
    assert!(updated.contains("[[step.seat]]"));
    assert!(!updated.contains("ignored"));
    assert!(!updated.contains("harness ="));
    assert!(!updated.contains("ultra"));
    assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), old);
    assert_eq!(store.read_relay("old").unwrap(), relay);
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn old_placement_and_limit_scope_keep_their_values() {
    let (root, store) = fixture();
    let path = root.join("relays/old.relay.toml");
    let old = r#"schema = 4
id = "msn_old"
slug = "old"
title = "Old"
rev = 3

[[step]]
id = "fmn_work"
title = "Work"
formation = "solo"
device = "builder/linux" # keep this comment
brief = { goal = "Do not change the word device here." }

[[limit]]
id = "lim_rounds"
target = "fmn_work"
rounds = 3
"#;
    std::fs::write(&path, old).unwrap();

    let relay = store.read_relay("old").unwrap();
    assert_eq!(relay.schema, 9);
    assert_eq!(relay.steps[0].node, "builder/linux");
    assert_eq!(relay.limits[0].attempts, Some(3));
    assert_eq!(relay.limits[0].scope, "fmn_work");
    assert_eq!(
        relay.steps[0].brief.as_ref().unwrap().goal,
        "Do not change the word device here."
    );
    let updated = std::fs::read_to_string(&path).unwrap();
    assert!(updated.contains("node = \"builder/linux\" # keep this comment"));
    assert!(updated.contains("scope = \"fmn_work\""));
    assert_eq!(std::fs::read_to_string(backup(&path)).unwrap(), old);
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn the_node_start_upgrades_every_stored_document_and_drops_the_old_copies_a_start_later() {
    let (root, store) = fixture();
    let node = root.parent().unwrap();
    // Two upgraded on an earlier read, their old copies kept for a save
    // that never came.
    store.layout_edit("old").unwrap();
    let earlier = [
        root.join("layout/old.layout.toml"),
        root.join("relays/old.relay.toml"),
    ];
    assert!(earlier.iter().all(|path| backup(path).exists()));
    // An archived relay and its layout, and a kept revision, in the old shape.
    let archived = [
        (root.join("relays/gone.relay.toml.deleted-archive_1"), RELAY),
        (
            root.join("layout/gone.layout.toml.deleted-archive_1"),
            LAYOUT,
        ),
        (root.join("history/old.000002.toml"), RELAY),
    ];
    std::fs::create_dir_all(root.join("history")).unwrap();
    for (path, text) in &archived {
        std::fs::write(path, text).unwrap();
    }
    // A copy Ahjo did not make, and a file that does not read.
    let mine = root.join("relays/mine.relay.toml.bak");
    std::fs::write(&mine, "kept").unwrap();
    let broken = root.join("relays/broken.relay.toml");
    std::fs::write(&broken, "schema = 1\nid = [").unwrap();

    let stuck = Store::upgrade_in(node, "build-1").unwrap();
    let stuck: Vec<_> = stuck.iter().map(|s| s.path.clone()).collect();
    assert_eq!(stuck, std::slice::from_ref(&broken));

    let upgraded_now = [
        (root.join("comments/old.comments.toml"), NOTES),
        archived[0].clone(),
        archived[1].clone(),
        archived[2].clone(),
    ];
    let current = |path: &Path| {
        let text = std::fs::read_to_string(path).unwrap();
        let stored: toml::Table = text.parse().unwrap();
        let schema = match path.to_str().unwrap() {
            p if p.contains(".layout.toml") => ahjo_relay_model::LAYOUT_SCHEMA,
            p if p.contains(".comments.toml") => ahjo_relay_model::COMMENTS_SCHEMA,
            _ => ahjo_relay_model::RELAY_SCHEMA,
        };
        assert_eq!(stored["schema"].as_integer(), Some(schema), "{text}");
        assert!(!text.contains("missionId"), "{text}");
    };
    // Upgraded at this start: the old copy stays for a rollback.
    for (path, old) in &upgraded_now {
        current(path);
        assert_eq!(&std::fs::read_to_string(backup(path)).unwrap(), old);
    }
    // Upgraded before it: this start drops the copies.
    for path in &earlier {
        current(path);
        assert!(!backup(path).exists());
        let mut marker = backup(path).into_os_string();
        marker.push(".ahjo-migration");
        assert!(!Path::new(&marker).exists());
    }
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "kept");
    assert_eq!(
        std::fs::read_to_string(&broken).unwrap(),
        "schema = 1\nid = ["
    );

    // A failed upgrade puts back what the build before it wrote.
    let back = Store::put_back_upgrades_in(node).unwrap();
    assert_eq!(back.len(), upgraded_now.len());
    for (path, old) in &upgraded_now {
        assert_eq!(&std::fs::read_to_string(path).unwrap(), old);
        assert!(!backup(path).exists());
    }
    earlier.iter().for_each(|path| current(path));

    // Started again, it upgrades them again. A restart of the same build,
    // as systemd makes after a crash, keeps the copies for a rollback
    // (ahjo-pza8); a start of another build has outlived them and drops
    // them, changing nothing else.
    assert_eq!(Store::upgrade_in(node, "build-1").unwrap().len(), 1);
    let upgraded: Vec<_> = (upgraded_now.iter())
        .map(|(path, _)| std::fs::read_to_string(path).unwrap())
        .collect();
    assert!(upgraded_now.iter().all(|(path, _)| backup(path).exists()));
    assert_eq!(Store::upgrade_in(node, "build-1").unwrap().len(), 1);
    assert!(upgraded_now.iter().all(|(path, _)| backup(path).exists()));
    assert_eq!(Store::upgrade_in(node, "build-2").unwrap().len(), 1);
    for ((path, _), before) in upgraded_now.iter().zip(&upgraded) {
        assert_eq!(&std::fs::read_to_string(path).unwrap(), before);
        assert!(!backup(path).exists(), "{}", path.display());
    }
    assert!(Store::put_back_upgrades_in(node).unwrap().is_empty());
    std::fs::remove_dir_all(node).unwrap();
}

/// A put-back checks the file as well as its copy: a file changed since its
/// upgrade keeps the change and its copy, and is named, while the others go
/// back (ahjo-pza8).
#[test]
fn a_file_changed_since_its_upgrade_is_not_put_back() {
    let (root, _store) = fixture();
    let node = root.parent().unwrap();
    assert!(Store::upgrade_in(node, "build-1").unwrap().is_empty());
    let relay = root.join("relays/old.relay.toml");
    let layout = root.join("layout/old.layout.toml");
    let changed = format!("{}\n# changed\n", std::fs::read_to_string(&relay).unwrap());
    std::fs::write(&relay, &changed).unwrap();

    let error = Store::put_back_upgrades_in(node).unwrap_err();
    assert!(
        error
            .message
            .contains("old.relay.toml changed since its upgrade"),
        "{}",
        error.message
    );
    assert!(
        error.message.starts_with("2 put back, 1 not"),
        "{}",
        error.message
    );
    assert_eq!(std::fs::read_to_string(&relay).unwrap(), changed);
    assert_eq!(std::fs::read_to_string(backup(&relay)).unwrap(), RELAY);
    assert_eq!(std::fs::read_to_string(&layout).unwrap(), LAYOUT);
    std::fs::remove_dir_all(node).unwrap();
}

/// Deleting a relay takes its kept copy with the archived file, so no copy
/// of it is put over a new relay of the same name (ahjo-pza8).
#[test]
fn a_deleted_relay_takes_its_kept_copy_along() {
    let (root, store) = fixture();
    let node = root.parent().unwrap();
    assert!(Store::upgrade_in(node, "build-1").unwrap().is_empty());
    let relay = root.join("relays/old.relay.toml");
    let edit = store.relay_edit("old").unwrap();
    let deleted = store
        .delete_relay(
            "old",
            ahjo_relay_model::Precondition {
                rev: edit.relay.rev,
                etag: edit.etag.clone(),
            },
        )
        .unwrap();
    let archived = root.join(format!(
        "relays/old.relay.toml.deleted-{}",
        deleted.archive_id
    ));
    assert!(!backup(&relay).exists());
    assert_eq!(std::fs::read_to_string(backup(&archived)).unwrap(), RELAY);
    let mut marker = backup(&archived).into_os_string();
    marker.push(".ahjo-migration");
    assert!(Path::new(&marker).exists());

    // A new relay of the old name is not touched by a put-back; the
    // archived one goes back as its build wrote it.
    std::fs::write(&relay, "new relay").unwrap();
    let back = Store::put_back_upgrades_in(node).unwrap();
    assert!(back.contains(&archived), "{back:?}");
    assert_eq!(std::fs::read_to_string(&relay).unwrap(), "new relay");
    assert_eq!(std::fs::read_to_string(&archived).unwrap(), RELAY);
    std::fs::remove_dir_all(node).unwrap();
}
