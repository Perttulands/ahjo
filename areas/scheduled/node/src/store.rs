//! One JSON file per prompt in the node's own folder, written whole and at
//! once, as CHROTE's store keeps them (`tsk_*.json`). A file is the
//! contract's [`ScheduledPrompt`], which refuses fields it does not know;
//! an older spelling is rewritten once on its first read (`upgrade`).
//!
//! A prompt's changed sends (`changed_sends`, ahjo-ndec.7) are left out of
//! its file while it has none, so a file without them reads and is written
//! byte for byte as before. A file that has them is new data, not a new
//! spelling: no upgrade removes them.
//!
//! Rolling back past this field: a node older than it does not read a file
//! that has changed sends (an unknown field), so it lists the prompt as
//! unreadable and holds it, saying why; it sends nothing for it and never
//! writes the file, which a node that reads it again picks up as it was.
//! Deleting such a prompt there deletes its file. This node reads them but
//! cannot send them yet, so it holds such a prompt too
//! (`service.rs`, module docs).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};

use ahjo_scheduled_contract::{
    SUBMIT_KEY_DISPATCHED, ScheduledPrompt, USER, actor_from, normalize_targets, valid_actor,
};
use serde_json::{Value, json};

/// Prompt files that do not read, by id, each with why.
pub type Unreadable = Vec<(String, anyhow::Error)>;

pub struct Store {
    dir: PathBuf,
    files: Mutex<()>,
}

/// `tsk_` and letters, digits, `_` and `-`: the only names a prompt file has.
pub fn safe_id(id: &str) -> bool {
    id.strip_prefix("tsk_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store {
            dir,
            files: Mutex::new(()),
        }
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        if !safe_id(id) {
            bail!("invalid prompt id");
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// Every prompt that reads, oldest first, then by id, and apart from
    /// them each file that does not, by id with its error. Only a folder
    /// that cannot be read fails the whole.
    pub fn list_all(&self) -> Result<(Vec<ScheduledPrompt>, Unreadable)> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((vec![], vec![])),
            Err(e) => return Err(e).with_context(|| format!("reading {}", self.dir.display())),
        };
        let mut prompts = vec![];
        let mut broken = vec![];
        for entry in entries {
            let name = entry
                .with_context(|| format!("reading {}", self.dir.display()))?
                .file_name()
                .to_string_lossy()
                .into_owned();
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            if safe_id(id) {
                match self.get(id) {
                    Ok(prompt) => prompts.extend(prompt),
                    Err(e) => broken.push((id.to_string(), e)),
                }
            }
        }
        prompts.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        broken.sort_by(|a, b| a.0.cmp(&b.0));
        Ok((prompts, broken))
    }

    /// The prompt, rewriting a legacy document once on its first read.
    pub fn get(&self, id: &str) -> Result<Option<ScheduledPrompt>> {
        let _files = self.files.lock().unwrap();
        let path = self.path(id)?;
        let raw = match std::fs::read(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let (mut prompt, migrated) = match serde_json::from_slice::<ScheduledPrompt>(&raw) {
            Ok(prompt) => (prompt, false),
            Err(current_error) => {
                let prompt = upgrade(&raw).with_context(|| {
                    format!(
                        "read scheduled prompt {} (current format: {current_error}; older formats failed too)",
                        path.display()
                    )
                })?;
                (prompt, true)
            }
        };
        if prompt.id != id {
            bail!(
                "scheduled prompt {} has id {:?}, expected {id:?}",
                path.display(),
                prompt.id
            );
        }
        prompt.targets = normalize_targets(prompt.targets);
        let migrated = upgrade_actors(&mut prompt)
            .with_context(|| format!("upgrading scheduled prompt {}", path.display()))?
            || migrated;
        // The prompt reads the same either way: a file that cannot be
        // rewritten now is said, and rewritten on a later read.
        if migrated && let Err(e) = self.write(&path, &prompt) {
            eprintln!(
                "ahjo: scheduled prompt {id} keeps its older file {} for now: {e:#}",
                path.display()
            );
        }
        Ok(Some(prompt))
    }

    /// Writes the prompt whole: a reader sees the old file or the new one.
    pub fn save(&self, prompt: &ScheduledPrompt) -> Result<()> {
        let _files = self.files.lock().unwrap();
        self.write(&self.path(&prompt.id)?, prompt)
    }

    fn write(&self, path: &Path, prompt: &ScheduledPrompt) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let mut raw = serde_json::to_vec_pretty(prompt)?;
        raw.push(b'\n');
        let tmp = self
            .dir
            .join(format!(".tmp-{}-{}.json", prompt.id, std::process::id()));
        write_private(&tmp, &raw)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// Removes the prompt; `false` if there was none.
    pub fn delete(&self, id: &str) -> Result<bool> {
        let _files = self.files.lock().unwrap();
        match std::fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

/// The prompts' folder in the node's folder, unless `[scheduled] dir` names one.
pub const FOLDER: &str = "scheduled-prompts";
/// Its name until ahjo-biq.38.4.
const OLD_FOLDER: &str = "scheduled-tasks";

/// Moves the node's old prompts' folder to [`FOLDER`] once; nothing to do
/// when there is none. Both there is refused, naming them, so no prompt is
/// lost or left behind.
pub fn move_old_folder(node_dir: &Path) -> Result<()> {
    let (old, new) = (node_dir.join(OLD_FOLDER), node_dir.join(FOLDER));
    match std::fs::symlink_metadata(&old) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", old.display())),
        Ok(_) => {}
    }
    if std::fs::symlink_metadata(&new).is_ok() {
        bail!(
            "both {} and {} exist; move the prompts you keep from the first into the second and remove it",
            old.display(),
            new.display()
        );
    }
    std::fs::rename(&old, &new)
        .with_context(|| format!("moving {} to {}", old.display(), new.display()))
}

/// Who acted, as the commands name an actor now (ahjo-b5j): CHROTE's
/// `user:<where>` and the older `human:<name>` are the user, and a bare name
/// such as the node's own `ahjo` or a session's `claude-7` is that agent,
/// `agent:<name>`. Whether any was rewritten; a name that makes no actor
/// even so is an error naming it, as the prompt cannot say who acted.
fn upgrade_actors(prompt: &mut ScheduledPrompt) -> Result<bool> {
    let mut rewrote = false;
    let actors = [&mut prompt.created_by, &mut prompt.updated_by]
        .into_iter()
        .chain(prompt.audit.iter_mut().map(|entry| &mut entry.actor));
    for actor in actors {
        if actor.is_empty() || valid_actor(actor) {
            continue;
        }
        let now = if actor.starts_with("user:") || actor.starts_with("human:") {
            USER.to_owned()
        } else {
            actor_from(actor)
        };
        if !valid_actor(&now) {
            bail!(
                "{actor:?} names no actor: the user, or an agent's name of letters, digits and ._@-"
            );
        }
        *actor = now;
        rewrote = true;
    }
    Ok(rewrote)
}

/// Brings an older prompt file to the current spelling, so the wire types
/// only accept that: CHROTE's and old Ahjo's camelCase first, then the
/// words from before a scheduled prompt's send was called a run.
fn upgrade(raw: &[u8]) -> Result<ScheduledPrompt> {
    let mut old: Value = serde_json::from_slice(raw)?;
    let camel = has_camel_key(&old);
    if camel {
        migrate_legacy(&mut old)?;
    }
    if !send_words(&mut old)? && !camel {
        bail!("no older fields found");
    }
    Ok(serde_json::from_value(old)?)
}

fn has_camel_key(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, item)| {
            key.bytes().any(|b| b.is_ascii_uppercase())
                || (key != "sessionIds" && key != "session_ids" && has_camel_key(item))
        }),
        Value::Array(items) => items.iter().any(has_camel_key),
        _ => false,
    }
}

/// The keys and audit actions a scheduled prompt's file had while its send
/// was called a run (until ahjo-biq.38.4), and their names now.
const RUN_KEYS: [(&str, &str); 4] = [
    ("next_run", "next_send"),
    ("last_run", "last_send"),
    ("recent_runs", "recent_sends"),
    ("attempt", "sending"),
];
const RUN_ACTIONS: [(&str, &str); 2] =
    [("run-now", "send-now"), ("scheduled-run", "scheduled-send")];

/// Renames the run words to send words; whether any was there.
fn send_words(document: &mut Value) -> Result<bool> {
    let prompt = document
        .as_object_mut()
        .context("prompt must be an object")?;
    let mut renamed = false;
    for (old, new) in RUN_KEYS {
        let Some(value) = prompt.shift_remove(old) else {
            continue;
        };
        if prompt.contains_key(new) {
            bail!("both {old:?} and {new:?} are set");
        }
        prompt.insert(new.into(), value);
        renamed = true;
    }
    if let Some(sending) = prompt.get_mut("sending").and_then(Value::as_object_mut)
        && let Some(id) = sending.shift_remove("run_id")
    {
        sending.insert("send_id".into(), id);
        renamed = true;
    }
    for entry in prompt
        .get_mut("audit")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let action = entry.get_mut("action");
        if let Some((_, new)) = action
            .as_ref()
            .and_then(|a| a.as_str())
            .and_then(|a| RUN_ACTIONS.iter().find(|(old, _)| *old == a))
        {
            *action.unwrap() = json!(new);
            renamed = true;
        }
    }
    Ok(renamed)
}

/// Old Ahjo and CHROTE prompt files used camelCase: snake_case keys, one
/// target in a list, and a delivery's receipt as it is said now.
fn migrate_legacy(old: &mut Value) -> Result<()> {
    let mut renamed = false;
    legacy_keys(old, &mut renamed)?;
    let prompt = old.as_object_mut().context("prompt must be an object")?;

    if let Some(target) = prompt.shift_remove("target") {
        renamed = true;
        if !target.is_null() {
            prompt
                .entry("targets")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .context("targets must be a list")?
                .push(target);
        }
    }
    if let Some(runs) = prompt.get_mut("recent_runs").and_then(Value::as_array_mut) {
        for run in runs {
            let Some(targets) = run.get_mut("targets").and_then(Value::as_array_mut) else {
                continue;
            };
            for target in targets {
                let target = target
                    .as_object_mut()
                    .context("run target must be an object")?;
                if let Some(submitted) = target.shift_remove("submitted") {
                    renamed = true;
                    let submitted = serde_json::from_value::<bool>(submitted)?;
                    let dispatched = match target.get("submit_key_dispatched") {
                        Some(value) => serde_json::from_value::<bool>(value.clone())?,
                        None => false,
                    };
                    target.insert(
                        "submit_key_dispatched".into(),
                        json!(submitted || dispatched),
                    );
                }
                if target.get("message").and_then(Value::as_str) == Some("pasted and submitted") {
                    target.insert("message".into(), json!(SUBMIT_KEY_DISPATCHED));
                }
                target.entry("status").or_insert_with(|| json!(""));
            }
        }
    }
    if !renamed {
        bail!("no legacy fields found");
    }
    // Older prompt documents omitted these fields. Keep the defaults used
    // when those files were read before this migration.
    for (key, default) in [
        ("name", json!("")),
        ("prompt", json!("")),
        ("targets", json!([])),
        ("schedule", json!({ "type": "" })),
        ("enabled", json!(false)),
        ("paused", json!(false)),
        ("created_at", json!(jiff::Timestamp::UNIX_EPOCH)),
        ("updated_at", json!(jiff::Timestamp::UNIX_EPOCH)),
    ] {
        prompt.entry(key).or_insert(default);
    }
    Ok(())
}

fn legacy_keys(value: &mut Value, renamed: &mut bool) -> Result<()> {
    match value {
        Value::Object(object) => {
            for (key, mut item) in std::mem::take(object) {
                if key.contains('_') {
                    bail!("legacy file contains snake_case field {key:?}");
                }
                // Keep the session labels exactly as stored.
                if key != "sessionIds" {
                    legacy_keys(&mut item, renamed)?;
                }
                let mut snake = String::with_capacity(key.len());
                for ch in key.chars() {
                    if ch.is_ascii_uppercase() {
                        snake.push('_');
                        *renamed = true;
                    }
                    snake.push(ch.to_ascii_lowercase());
                }
                object.insert(snake, item);
            }
        }
        Value::Array(items) => {
            for item in items {
                legacy_keys(item, renamed)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A scheduled prompt's file holds its prompt text: readable by its owner only.
fn write_private(path: &Path, raw: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("writing {}", path.display()))?;
    file.write_all(raw)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The node's own `ahjo` is `agent:ahjo` now, in every actor field,
    /// rewritten once; the user and other agents stay as they were.
    #[test]
    fn the_nodes_own_actor_is_rewritten_once_as_an_agent() {
        let dir = ahjo_testkit::fresh_dir("scheduled-actors");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_actors.json");
        std::fs::write(
            &path,
            r#"{"id":"tsk_actors","name":"n","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"interval","every_minutes":5,"timezone":"UTC"},
            "enabled":true,"paused":false,"created_at":"2026-06-27T14:00:00Z",
            "updated_at":"2026-06-27T14:00:00Z","created_by":"ahjo","updated_by":"user",
            "audit":[{"at":"2026-06-27T14:00:00Z","actor":"ahjo","action":"created"},
                     {"at":"2026-06-27T14:01:00Z","actor":"agent:writer","action":"paused"},
                     {"at":"2026-06-27T14:02:00Z","actor":"claude-7","action":"resumed"},
                     {"at":"2026-06-27T14:03:00Z","actor":"user:dashboard","action":"paused"},
                     {"at":"2026-06-27T14:04:00Z","actor":"human:perttu","action":"resumed"}]}"#,
        )
        .unwrap();
        let prompt = store.get("tsk_actors").unwrap().unwrap();
        assert_eq!(
            (prompt.created_by.as_str(), prompt.updated_by.as_str()),
            ("agent:ahjo", "user")
        );
        let actors: Vec<_> = prompt.audit.iter().map(|a| a.actor.as_str()).collect();
        assert_eq!(
            actors,
            [
                "agent:ahjo",
                "agent:writer",
                "agent:claude-7",
                "user",
                "user"
            ]
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("\"ahjo\""), "{saved}");
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        store.get("tsk_actors").unwrap().unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            written,
            "rewritten once"
        );
    }

    /// An actor the upgrade cannot name is said, not kept as written: the
    /// prompt is listed as unreadable, with the name.
    #[test]
    fn an_actor_that_names_nobody_is_an_upgrade_failure() {
        let dir = ahjo_testkit::fresh_dir("scheduled-bad-actor");
        let store = Store::new(dir.clone());
        std::fs::write(
            dir.join("tsk_bad.json"),
            r#"{"id":"tsk_bad","name":"n","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"interval","every_minutes":5,"timezone":"UTC"},
            "enabled":true,"paused":false,"created_at":"2026-06-27T14:00:00Z",
            "updated_at":"2026-06-27T14:00:00Z","created_by":"two words","updated_by":"user",
            "audit":[]}"#,
        )
        .unwrap();
        let (prompts, broken) = store.list_all().unwrap();
        assert!(prompts.is_empty());
        assert_eq!(broken.len(), 1);
        assert!(format!("{:#}", broken[0].1).contains("\"two words\" names no actor"));
    }

    /// A rewrite only of how a file is spelled never stops the prompt: a
    /// folder it cannot write in still reads it, as the rewrite would.
    #[cfg(unix)]
    #[test]
    fn a_prompt_whose_rewrite_cannot_be_written_still_reads() {
        use std::os::unix::fs::PermissionsExt;
        let dir = ahjo_testkit::fresh_dir("scheduled-unwritable");
        let store = Store::new(dir.clone());
        std::fs::write(
            dir.join("tsk_locked.json"),
            r#"{"id":"tsk_locked","name":"n","prompt":"p","targets":[{"session_name":"ops"}],
            "schedule":{"type":"interval","every_minutes":5,"timezone":"UTC"},
            "enabled":true,"paused":false,"created_at":"2026-06-27T14:00:00Z",
            "updated_at":"2026-06-27T14:00:00Z","created_by":"ahjo","updated_by":"user",
            "audit":[]}"#,
        )
        .unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let read = store.get("tsk_locked");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(read.unwrap().unwrap().created_by, "agent:ahjo");
        let kept = std::fs::read_to_string(dir.join("tsk_locked.json")).unwrap();
        assert!(kept.contains(r#""created_by":"ahjo""#), "{kept}");
    }

    #[test]
    fn legacy_files_are_upgraded_once_without_losing_targets_or_send_history() {
        let dir = ahjo_testkit::fresh_dir("scheduled-migration");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_legacy.json");
        std::fs::write(
            &path,
            r#"{
            "id": "tsk_legacy", "name": "old prompt", "prompt": "nudge",
            "target": {"sessionName": " Ops_team ", "unixUser": "alice"},
            "sessionIds": {"alice/Ops_team": "$3 4200:99"},
            "schedule": {"type": "interval", "everyMinutes": 15, "timezone": "UTC"},
            "createdAt": "2026-06-27T14:00:00Z", "updatedAt": "2026-06-27T14:00:00.123456789Z",
            "recentRuns": [{
                "id": "run1", "trigger": "manual", "status": "success",
                "startedAt": "2026-06-27T14:00:01Z", "finishedAt": "2026-06-27T14:00:02Z",
                "targets": [{
                    "sessionName": "Ops_team", "unixUser": "alice", "status": "success",
                    "submitted": true, "message": "pasted and submitted"
                }]
            }],
            "attempt": {"runId": "run2", "trigger": "manual", "startedAt": "2026-06-27T15:00:00Z"}
        }"#,
        )
        .unwrap();

        let prompt = store.get("tsk_legacy").unwrap().unwrap();
        assert_eq!(prompt.targets[0].label(), "alice/Ops_team");
        assert_eq!(prompt.session_ids["alice/Ops_team"], "$3 4200:99");
        assert_eq!(
            prompt.updated_at.to_string(),
            "2026-06-27T14:00:00.123456789Z"
        );
        let receipt = &prompt.recent_sends[0].targets[0];
        assert!(receipt.submit_key_dispatched);
        assert_eq!(receipt.message, SUBMIT_KEY_DISPATCHED);
        assert_eq!(prompt.sending.as_ref().unwrap().send_id, "run2");

        let saved = std::fs::read(&path).unwrap();
        let document: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(document["targets"][0]["session_name"], "Ops_team");
        assert_eq!(document["schedule"]["every_minutes"], 15);
        assert_eq!(
            document["recent_sends"][0]["targets"][0]["submit_key_dispatched"],
            true
        );
        for old in [
            "target",
            "sessionName",
            "unixUser",
            "sessionIds",
            "everyMinutes",
            "updatedAt",
            "recentRuns",
            "submitted",
            "runId",
            "recent_runs",
            "attempt",
            "run_id",
        ] {
            assert!(!String::from_utf8_lossy(&saved).contains(&format!("\"{old}\"")));
        }

        // A subsequent read preserves the formatting.
        let compact = document.to_string();
        std::fs::write(&path, &compact).unwrap();
        assert_eq!(store.get("tsk_legacy").unwrap(), Some(prompt));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), compact);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_in_neither_format_is_reported_by_name_and_left_intact() {
        let dir = ahjo_testkit::fresh_dir("scheduled-invalid");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_mixed.json");
        let mixed = r#"{"id":"tsk_mixed","createdAt":"2026-06-27T14:00:00Z","schedule":{"type":"interval","every_minutes":20}}"#;
        std::fs::write(&path, mixed).unwrap();
        let error = store.get("tsk_mixed").unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("tsk_mixed.json"), "{message}");
        assert!(message.contains("every_minutes"), "{message}");
        assert_eq!(std::fs::read_to_string(path).unwrap(), mixed);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A pending send written in snake_case while it was called an attempt
    /// (`attempt` with `run_id`) reads as `sending` with `send_id`, so the
    /// prompt is still held unconfirmed rather than sent again.
    #[test]
    fn a_pending_attempt_with_its_run_id_is_upgraded_to_sending() {
        let dir = ahjo_testkit::fresh_dir("scheduled-pending-attempt");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_pending.json");
        std::fs::write(
            &path,
            r#"{"id":"tsk_pending","name":"p","prompt":"nudge","targets":[{"session_name":"ops"}],
            "schedule":{"type":"interval","every_minutes":5,"timezone":"UTC"},
            "enabled":true,"paused":false,"next_run":"2026-11-30T10:05:00Z",
            "created_at":"2026-11-30T09:00:00Z","updated_at":"2026-11-30T10:00:00Z",
            "attempt":{"run_id":"run_mid","trigger":"scheduled","started_at":"2026-11-30T10:00:00Z"}}"#,
        )
        .unwrap();
        let prompt = store.get("tsk_pending").unwrap().unwrap();
        let sending = prompt.sending.as_ref().expect("the pending send survives");
        assert_eq!(sending.send_id, "run_mid");
        assert_eq!(sending.trigger, "scheduled");
        assert_eq!(
            prompt.next_send.unwrap().to_string(),
            "2026-11-30T10:05:00Z"
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        for older in ["\"attempt\"", "\"run_id\"", "\"next_run\""] {
            assert!(!saved.contains(older), "{older} in {saved}");
        }
        assert!(saved.contains("\"send_id\""), "{saved}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Both folders there is refused and moves nothing: the prompts in
    /// each stay where they are until the user merges them.
    #[test]
    fn an_old_folder_beside_the_new_one_is_refused_and_left_alone() {
        let node = ahjo_testkit::fresh_dir("scheduled-both-folders");
        std::fs::create_dir_all(node.join(OLD_FOLDER)).unwrap();
        std::fs::create_dir_all(node.join(FOLDER)).unwrap();
        std::fs::write(node.join(OLD_FOLDER).join("tsk_a.json"), "{}").unwrap();
        let error = format!("{:#}", move_old_folder(&node).unwrap_err());
        assert!(
            error.contains(OLD_FOLDER) && error.contains(FOLDER),
            "{error}"
        );
        assert!(node.join(OLD_FOLDER).join("tsk_a.json").exists());
        std::fs::remove_dir_all(node).unwrap();
    }

    /// A file as a node wrote it before changed sends, pretty and with its
    /// trailing newline.
    const CURRENT: &str = r#"{
  "id": "tsk_daily",
  "name": "Morning",
  "prompt": "Say what you did",
  "targets": [
    {
      "session_name": "ops"
    }
  ],
  "schedule": {
    "type": "cron",
    "expression": "0 9 * * *",
    "timezone": "Europe/Helsinki"
  },
  "enabled": true,
  "paused": false,
  "next_send": "2026-12-01T07:00:00Z",
  "created_by": "user",
  "updated_by": "user",
  "created_at": "2026-11-01T00:00:00Z",
  "updated_at": "2026-11-01T00:00:00Z"
}
"#;

    /// An old file is neither rewritten when read nor changed when saved
    /// again as it read.
    #[test]
    fn an_old_file_reads_and_saves_without_changing_a_byte() {
        let dir = ahjo_testkit::fresh_dir("scheduled-old-bytes");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_daily.json");
        std::fs::write(&path, CURRENT).unwrap();
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        let prompt = store.get("tsk_daily").unwrap().unwrap();
        assert!(prompt.changed_sends.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), CURRENT);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            written,
            "not rewritten"
        );
        store.save(&prompt).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), CURRENT);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Changed sends survive a save and a read, and an actor's upgrade on
    /// the first read keeps them and the history beside them.
    #[test]
    fn changed_sends_survive_save_reload_and_the_actor_upgrade() {
        let dir = ahjo_testkit::fresh_dir("scheduled-changed-sends");
        let store = Store::new(dir.clone());
        let path = dir.join("tsk_daily.json");
        let mut document: Value = serde_json::from_str(CURRENT).unwrap();
        document["created_by"] = json!("ahjo");
        document["changed_sends"] = json!([
            {"nominal": "2026-12-01T07:00:00Z", "change": {"move_to": "2026-12-03T13:00:00Z"}},
            {"nominal": "2026-12-02T07:00:00Z", "change": "skip"},
        ]);
        document["audit"] =
            json!([{"at": "2026-11-01T00:00:00Z", "actor": "ahjo", "action": "created"}]);
        std::fs::write(&path, document.to_string()).unwrap();

        let prompt = store.get("tsk_daily").unwrap().unwrap();
        assert_eq!(prompt.created_by, "agent:ahjo");
        assert_eq!(prompt.audit[0].actor, "agent:ahjo");
        assert_eq!(prompt.changed_sends.len(), 2);
        let upgraded: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(upgraded["created_by"], "agent:ahjo", "rewritten once");
        assert_eq!(upgraded["changed_sends"], document["changed_sends"]);

        let mut renamed = prompt.clone();
        renamed.name = "Mornings".into();
        store.save(&renamed).unwrap();
        let again = store.get("tsk_daily").unwrap().unwrap();
        assert_eq!(again, renamed);
        assert_eq!(again.send_changes().unwrap().iter().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ids_are_prompt_names_only() {
        assert!(safe_id("tsk_mbx1_ab12"));
        assert!(!safe_id("tsk_"));
        assert!(!safe_id("tsk_../x"));
        assert!(!safe_id("run_1"));
    }
}
