//! Stepwise upgrades for relay definitions and their layout and comments.
//! The caller validates the upgraded text before publishing it.

use ahjo_relay_model::{CommentKind, Comments, HARNESS_DEFAULT_MODEL, Layout, Relay, SavedAgent};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, TableLike, Value};

use crate::Error;

#[derive(Clone, Copy)]
pub(crate) enum DocumentKind {
    Relay,
    Layout,
    /// Called notes up to schema 4.
    Comments,
}

impl DocumentKind {
    fn current_schema(self) -> i64 {
        match self {
            Self::Relay => ahjo_relay_model::RELAY_SCHEMA,
            Self::Layout => ahjo_relay_model::LAYOUT_SCHEMA,
            Self::Comments => ahjo_relay_model::COMMENTS_SCHEMA,
        }
    }

    pub(crate) fn validate(self, text: &str) -> Result<(), Error> {
        match self {
            Self::Relay => Relay::parse(text).map(|_| ()),
            Self::Layout => Layout::parse(text).map(|_| ()),
            Self::Comments => Comments::parse(text).map(|_| ()),
        }
    }
}

/// Returns upgraded and validated TOML, or None when no migration is needed.
pub(crate) fn upgrade_text(
    raw: &str,
    kind: DocumentKind,
    agent: impl FnMut(&str, &str, &str) -> Option<SavedAgent>,
) -> Result<Option<String>, Error> {
    upgrade_document(raw, kind, agent, None)
}

/// [`upgrade_text`], told when the relay a comments document belongs to
/// was first saved, so its purpose can be told from a request.
pub(crate) fn upgrade_document(
    raw: &str,
    kind: DocumentKind,
    mut agent: impl FnMut(&str, &str, &str) -> Option<SavedAgent>,
    relay_created: Option<&str>,
) -> Result<Option<String>, Error> {
    let mut document: DocumentMut = raw.parse().map_err(|error: toml_edit::TomlError| {
        Error::new("invalid_definition_source", error.to_string())
    })?;
    let schema = document
        .get("schema")
        .and_then(Item::as_integer)
        .ok_or_else(|| Error::new("unsupported_schema", "document has no schema"))?;
    let current = kind.current_schema();
    let mut removed_fresh = false;
    if matches!(kind, DocumentKind::Relay) && schema == current {
        removed_fresh = remove_fresh(document.as_table_mut())?;
    }
    if schema == current && !removed_fresh {
        return Ok(None);
    }
    let mut version = schema;
    while version < current {
        version = match (kind, version) {
            (DocumentKind::Relay | DocumentKind::Layout, 1) => {
                rename_keys(document.as_table_mut(), false)?;
                2
            }
            (DocumentKind::Relay, 2) => {
                upgrade_steps(document.as_table_mut())?;
                3
            }
            (DocumentKind::Relay, 3) => {
                upgrade_seats(document.as_table_mut(), &mut agent)?;
                4
            }
            (DocumentKind::Relay, 4) => {
                upgrade_environment_and_scope(document.as_table_mut())?;
                5
            }
            (DocumentKind::Relay, 5) => {
                upgrade_issue(document.as_table_mut())?;
                6
            }
            (DocumentKind::Layout, 2) => {
                rename_field(document.as_table_mut(), "node", "card")?;
                3
            }
            (DocumentKind::Comments, 2) => {
                rename_keys(document.as_table_mut(), false)?;
                3
            }
            (DocumentKind::Relay, 6) => {
                upgrade_relay_words(document.as_table_mut())?;
                7
            }
            (DocumentKind::Layout, 3) => {
                rename_field(document.as_table_mut(), "mission_id", "relay_id")?;
                rename_field(document.as_table_mut(), "mission_rev", "relay_rev")?;
                4
            }
            (DocumentKind::Comments, 3) => {
                upgrade_notes_words(document.as_table_mut())?;
                4
            }
            (DocumentKind::Comments, 4) => {
                upgrade_to_comments(document.as_table_mut(), relay_created)?;
                5
            }
            (DocumentKind::Relay, 7) => {
                rename_gate_kind(document.as_table_mut(), "human", "user")?;
                name_the_user(document.as_table_mut(), "updated_by");
                8
            }
            (DocumentKind::Comments, 5) => {
                upgrade_comment_authors(document.as_table_mut())?;
                6
            }
            (DocumentKind::Layout, 4) => {
                rename_field(document.as_table_mut(), "edge", "wire")?;
                5
            }
            (DocumentKind::Relay, 8) => {
                if let Some(cards) = document.get_mut("input_card") {
                    for_table_array(cards, &mut |card| {
                        rename_field(card, "human_channel", "user_channel")
                    })?;
                }
                9
            }
            _ => {
                return Err(Error::new(
                    "unsupported_schema",
                    format!("no document upgrade from schema {version}"),
                ));
            }
        };
        let decor = document["schema"]
            .as_value()
            .map(|value| value.decor().clone());
        let mut replacement = toml_edit::Value::from(version);
        if let Some(decor) = decor {
            *replacement.decor_mut() = decor;
        }
        *document
            .as_table_mut()
            .get_mut("schema")
            .expect("schema exists") = Item::Value(replacement);
    }
    if matches!(kind, DocumentKind::Relay) && schema != current {
        remove_fresh(document.as_table_mut())?;
    }
    if version != current {
        return Err(Error::new(
            "unsupported_schema",
            format!("unsupported document schema {schema}"),
        ));
    }
    let upgraded = document.to_string();
    kind.validate(&upgraded)?;
    Ok(Some(upgraded))
}

fn remove_fresh(relay: &mut dyn TableLike) -> Result<bool, Error> {
    let mut removed = false;
    if let Some(steps) = relay.get_mut("step") {
        for_table_array(steps, &mut |step| {
            removed |= step.remove("fresh").is_some();
            Ok(())
        })?;
    }
    Ok(removed)
}

/// Upgrade the graph's unit of work while retaining titles, ids and prose.
fn upgrade_steps(relay: &mut dyn TableLike) -> Result<(), Error> {
    if let Some(formations) = relay.get_mut("formation") {
        for_table_array(formations, &mut |step| {
            rename_field(step, "type", "formation")
        })?;
    }
    rename_gate_kind(relay, "formation", "step")?;
    rename_field(relay, "formation", "step")
}

fn upgrade_seats(
    relay: &mut dyn TableLike,
    resolve: &mut impl FnMut(&str, &str, &str) -> Option<SavedAgent>,
) -> Result<(), Error> {
    let Some(steps) = relay.get_mut("step") else {
        return Ok(());
    };
    for_table_array(steps, &mut |step| {
        let step_id = step
            .get("id")
            .and_then(Item::as_str)
            .unwrap_or("")
            .to_owned();
        if let Some(seats) = step.get_mut("slot") {
            for_table_array(seats, &mut |seat| {
                seat.remove("agent");
                rename_field(seat, "agent_id", "agent")?;
                let id = seat.get("id").and_then(Item::as_str).unwrap_or("");
                let agent_id = seat.get("agent").and_then(Item::as_str).unwrap_or("");
                if agent_id.is_empty() {
                    return Ok(());
                }
                let agent = resolve(&step_id, id, agent_id);
                // A blank old model always used the harness default. Preserve
                // that choice even when the named agent cannot be read today.
                if agent.as_ref().is_none_or(|agent| !agent.model.is_empty())
                    && seat
                        .get("model")
                        .is_none_or(|model| model.as_str() == Some(""))
                {
                    seat.insert("model", toml_edit::value(HARNESS_DEFAULT_MODEL));
                }
                let Some(agent) = agent else {
                    return Ok(());
                };
                for (field, default) in [
                    ("harness", agent.harness.as_str()),
                    ("effort", agent.effort.as_str()),
                    ("model", agent.model.as_str()),
                ] {
                    if seat.get(field).and_then(Item::as_str) == Some(default) {
                        seat.remove(field);
                    }
                }
                Ok(())
            })?;
        }
        rename_field(step, "slot", "seat")
    })
}

fn upgrade_environment_and_scope(relay: &mut dyn TableLike) -> Result<(), Error> {
    if let Some(steps) = relay.get_mut("step") {
        for_table_array(steps, &mut |step| {
            rename_field(step, "device", "environment")
        })?;
    }
    if let Some(limits) = relay.get_mut("limit") {
        for_table_array(limits, &mut |limit| rename_field(limit, "target", "scope"))?;
    }
    Ok(())
}

fn upgrade_issue(relay: &mut dyn TableLike) -> Result<(), Error> {
    let mut declared = std::collections::HashSet::new();
    if let Some(cards) = relay.get_mut("input_card") {
        let mut first = true;
        for_table_array(cards, &mut |card| {
            if first {
                first = false;
                if let Some(inputs) = card.get_mut("inputs") {
                    for_table_array(inputs, &mut |input| {
                        if let Some(name) = input.get("name").and_then(Item::as_str) {
                            declared.insert(name.to_owned());
                        }
                        Ok(())
                    })?;
                }
            }
            Ok(())
        })?;
    }
    if let Some(steps) = relay.get_mut("step") {
        for_table_array(steps, &mut |step| {
            if let Some(brief) = step.get_mut("brief").and_then(Item::as_table_like_mut) {
                rename_field(brief, "work", "issue")?;
                rename_field(brief, "bead", "issue")?;
                if let Some(goal) = brief.get_mut("goal").and_then(Item::as_value_mut)
                    && let Some(text) = goal.as_str()
                {
                    let mut out = String::new();
                    let mut rest = text;
                    while let Some(pos) = rest.find('{') {
                        out.push_str(&rest[..pos]);
                        rest = &rest[pos..];
                        if rest.starts_with("{{") {
                            out.push_str("{{");
                            rest = &rest[2..];
                        } else if let Some(tail) = rest.strip_prefix("{bead}") {
                            if declared.contains("bead") {
                                out.push_str("{bead}");
                            } else if declared.contains("issue") {
                                out.push_str("{issue.ref}");
                            } else {
                                out.push_str("{issue}");
                            }
                            rest = tail;
                        } else {
                            out.push('{');
                            rest = &rest[1..];
                        }
                    }
                    out.push_str(rest);
                    if out != text {
                        let decor = goal.decor().clone();
                        *goal = Value::from(out);
                        *goal.decor_mut() = decor;
                    }
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The words settled when missions became relays: a wire, a judge, a lead
/// seat, the node a step runs on and a limit's attempts.
fn upgrade_relay_words(relay: &mut dyn TableLike) -> Result<(), Error> {
    rename_gate_kind(relay, "step", "judge")?;
    if let Some(steps) = relay.get_mut("step") {
        for_table_array(steps, &mut |step| {
            rename_field(step, "environment", "node")?;
            match step.get_mut("seat") {
                Some(seats) => {
                    for_table_array(seats, &mut |seat| rename_field(seat, "controller", "lead"))
                }
                None => Ok(()),
            }
        })?;
    }
    if let Some(limits) = relay.get_mut("limit") {
        for_table_array(limits, &mut |limit| {
            rename_field(limit, "rounds", "attempts")
        })?;
    }
    rename_field(relay, "connection", "wire")
}

/// The relay's own comments are on the target `relay`, which was `mission`.
fn upgrade_notes_words(notes: &mut dyn TableLike) -> Result<(), Error> {
    rename_field(notes, "mission_id", "relay_id")?;
    if let Some(entries) = notes.get_mut("entry") {
        for_table_array(entries, &mut |entry| {
            if let Some(target) = entry.get_mut("target").and_then(Item::as_value_mut)
                && target.as_str() == Some("mission")
            {
                replace_keeping_format(target, "relay");
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// How soon after a relay was first saved `relay create --note` wrote its
/// purpose: the steps it sketched are saved in between, in moments.
const PURPOSE_WINDOW: time::Duration = time::Duration::seconds(30);

/// Notes become comments. Each thread of schema 4 (the entries on one
/// target) becomes one comment of kind `change` on that target, its entries
/// its replies, so a thread that was resolved stays resolved. The file's
/// first entry, when it is on the relay and was written within
/// [`PURPOSE_WINDOW`] of `relay_created`, is what `relay create --note`
/// kept as the relay's purpose: it becomes an annotation of its own, and
/// the relay's later entries a comment. Without that time it stays a
/// request, open as it was.
fn upgrade_to_comments(
    notes: &mut dyn TableLike,
    relay_created: Option<&str>,
) -> Result<(), Error> {
    let invalid = |message: String| Error::new("invalid_definition_source", message);
    let entries: Vec<Table> = match notes.remove("entry") {
        None => Vec::new(),
        Some(Item::ArrayOfTables(tables)) => tables.into_iter().collect(),
        Some(Item::Value(Value::Array(values))) => values
            .into_iter()
            .map(|value| match value {
                Value::InlineTable(table) => Ok(table.into_table()),
                _ => Err(invalid("a note entry is not a table".into())),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(invalid("entry is not a list of tables".into())),
    };
    let instant = |at: &str| {
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()
    };
    let created = relay_created.and_then(instant);
    // (kind, on, replies), in the order each thread was begun.
    let mut comments: Vec<(CommentKind, String, Vec<Table>)> = Vec::new();
    for (index, mut entry) in entries.into_iter().enumerate() {
        let target = (entry.remove("target"))
            .and_then(|target| target.as_str().map(str::to_owned))
            .ok_or_else(|| invalid("a note entry has no target".into()))?;
        // Written in the order built here, not where the entry stood.
        entry.set_position(None);
        let written = (entry.get("created_at"))
            .and_then(|at| match at.as_value()? {
                Value::String(text) => Some(text.value().clone()),
                Value::Datetime(datetime) => Some(datetime.value().to_string()),
                _ => None,
            })
            .and_then(|at| instant(&at));
        let purpose = index == 0
            && target == ahjo_relay_model::ON_RELAY
            && created
                .zip(written)
                .is_some_and(|(created, written)| (written - created).abs() <= PURPOSE_WINDOW);
        if purpose {
            entry.remove("resolves");
            comments.push((CommentKind::Annotation, target, vec![entry]));
        } else if let Some((_, _, replies)) = (comments.iter_mut())
            .find(|(kind, on, _)| *kind == CommentKind::Change && *on == target)
        {
            replies.push(entry);
        } else {
            comments.push((CommentKind::Change, target, vec![entry]));
        }
    }
    let mut taken: std::collections::HashSet<String> = comments
        .iter()
        .flat_map(|(_, _, replies)| replies)
        .filter_map(|reply| reply.get("id").and_then(Item::as_str).map(str::to_owned))
        .collect();
    let mut array = ArrayOfTables::new();
    for (kind, on, replies) in comments {
        let first = replies[0]
            .get("id")
            .and_then(Item::as_str)
            .unwrap_or_default();
        let base = format!(
            "cmt_{}",
            first.split_once('_').map_or(first, |(_, rest)| rest)
        );
        let mut id = base.clone();
        let mut n = 1;
        while !taken.insert(id.clone()) {
            n += 1;
            id = format!("{base}_{n}");
        }
        let mut comment = Table::new();
        comment.insert("id", toml_edit::value(id));
        comment.insert("kind", toml_edit::value(kind.as_str()));
        comment.insert("on", toml_edit::value(on));
        comment.insert("reply", Item::ArrayOfTables(replies.into_iter().collect()));
        array.push(comment);
    }
    if !array.is_empty() {
        notes.insert("comment", Item::ArrayOfTables(array));
    }
    Ok(())
}

/// The user was `human:<name>` until relay schema 8 and comments schema 6.
pub(crate) fn is_old_user(actor: &str) -> bool {
    actor.starts_with("human:")
}

/// Names the user `user` in `field`, where it named them the old way.
fn name_the_user(table: &mut dyn TableLike, field: &str) {
    if let Some(value) = table.get_mut(field).and_then(Item::as_value_mut)
        && value.as_str().is_some_and(is_old_user)
    {
        replace_keeping_format(value, ahjo_relay_model::USER);
    }
}

/// Every reply the user wrote, and the last change they made, name them `user`.
fn upgrade_comment_authors(comments: &mut dyn TableLike) -> Result<(), Error> {
    name_the_user(comments, "updated_by");
    let Some(all) = comments.get_mut("comment") else {
        return Ok(());
    };
    for_table_array(all, &mut |comment| {
        if let Some(replies) = comment.get_mut("reply") {
            for_table_array(replies, &mut |reply| {
                name_the_user(reply, "author");
                Ok(())
            })?;
        }
        Ok(())
    })
}

/// Renames a gate kind in every gate, refusing a gate that names both.
fn rename_gate_kind(relay: &mut dyn TableLike, old: &str, new: &str) -> Result<(), Error> {
    let Some(gates) = relay.get_mut("gate") else {
        return Ok(());
    };
    for_table_array(gates, &mut |gate| {
        let Some(kinds) = gate.get_mut("kinds").and_then(Item::as_array_mut) else {
            return Ok(());
        };
        let named = |word: &str| kinds.iter().any(|kind| kind.as_str() == Some(word));
        if named(old) && named(new) {
            return Err(Error::new(
                "invalid_definition_source",
                format!("gate kinds contain both {old} and {new}"),
            ));
        }
        for value in kinds.iter_mut().filter(|kind| kind.as_str() == Some(old)) {
            replace_keeping_format(value, new);
        }
        Ok(())
    })
}

/// Replaces a string value, keeping the comments and spacing around it.
fn replace_keeping_format(value: &mut Value, new: &str) {
    let decor = value.decor().clone();
    *value = Value::from(new);
    *value.decor_mut() = decor;
}

fn for_table_array(
    item: &mut Item,
    apply: &mut impl FnMut(&mut dyn TableLike) -> Result<(), Error>,
) -> Result<(), Error> {
    match item {
        Item::ArrayOfTables(tables) => {
            for table in tables.iter_mut() {
                apply(table)?;
            }
        }
        Item::Value(Value::Array(values)) => {
            for value in values.iter_mut() {
                if let Some(table) = value.as_inline_table_mut() {
                    apply(table)?;
                }
            }
        }
        _ => (),
    }
    Ok(())
}

pub(crate) fn rename_field(table: &mut dyn TableLike, old: &str, new: &str) -> Result<(), Error> {
    if !table.contains_key(old) {
        return Ok(());
    }
    if table.contains_key(new) {
        return Err(Error::new(
            "invalid_definition_source",
            format!("both {old} and {new} are present"),
        ));
    }
    let decor = table
        .get_key_value(old)
        .map(|(key, _)| (key.leaf_decor().clone(), key.dotted_decor().clone()));
    let value = table.remove(old).expect("key was present");
    table.insert(new, value);
    if let (Some((leaf, dotted)), Some((mut key, _))) = (decor, table.get_key_value_mut(new)) {
        *key.leaf_decor_mut() = leaf;
        *key.dotted_decor_mut() = dotted;
    }
    Ok(())
}

/// Only keys belonging to the document model are renamed. Values, including
/// text, names, references, and arbitrary user-authored strings, stay as-is.
/// Rename TOML keys recursively while preserving values and key decoration.
/// Use only on structures whose map keys belong to the protocol, rather than
/// free-form maps where a user chooses the keys.
pub(crate) fn rename_camel_keys(document: &mut DocumentMut) -> Result<(), Error> {
    rename_keys(document.as_table_mut(), true)
}

fn rename_keys(table: &mut dyn TableLike, all: bool) -> Result<(), Error> {
    const RENAMES: &[(&str, &str)] = &[
        ("inputCard", "input_card"),
        ("updatedBy", "updated_by"),
        ("updatedAt", "updated_at"),
        ("inputHint", "input_hint"),
        ("humanChannel", "human_channel"),
        ("agentId", "agent_id"),
        ("checkVersion", "check_version"),
        ("checkValue", "check_value"),
        ("warnSeconds", "warn_seconds"),
        ("whenSpent", "when_spent"),
        ("missionId", "mission_id"),
        ("missionRev", "mission_rev"),
        ("createdAt", "created_at"),
        ("editedAt", "edited_at"),
    ];
    let changes: Vec<_> = table
        .iter()
        .filter_map(|(key, _)| {
            let mapped = RENAMES
                .iter()
                .find_map(|(old, new)| (*old == key).then(|| (*new).to_owned()));
            let mapped = mapped.or_else(|| all.then(|| snake_case(key)));
            mapped
                .filter(|new| new != key)
                .map(|new| (key.to_owned(), new))
        })
        .collect();
    for (old, new) in changes {
        if table.contains_key(&new) {
            return Err(Error::new(
                "invalid_definition_source",
                format!("both {old} and {new} are present"),
            ));
        }
        let decor = table
            .get_key_value(&old)
            .map(|(key, _)| (key.leaf_decor().clone(), key.dotted_decor().clone()));
        let value = table.remove(&old).expect("key was present");
        table.insert(&new, value);
        if let (Some((leaf, dotted)), Some((mut key, _))) = (decor, table.get_key_value_mut(&new)) {
            *key.leaf_decor_mut() = leaf;
            *key.dotted_decor_mut() = dotted;
        }
    }
    for (_, item) in table.iter_mut() {
        rename_item(item, all)?;
    }
    Ok(())
}

fn rename_item(item: &mut Item, all: bool) -> Result<(), Error> {
    match item {
        Item::Table(table) => rename_keys(table, all),
        Item::ArrayOfTables(tables) => {
            for table in tables.iter_mut() {
                rename_keys(table, all)?;
            }
            Ok(())
        }
        Item::Value(value) => rename_value(value, all),
        Item::None => Ok(()),
    }
}

fn rename_value(value: &mut Value, all: bool) -> Result<(), Error> {
    match value {
        Value::InlineTable(table) => rename_keys(table, all),
        Value::Array(array) => {
            for value in array.iter_mut() {
                rename_value(value, all)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn snake_case(key: &str) -> String {
    let mut name = String::with_capacity(key.len());
    for c in key.chars() {
        if c.is_ascii_uppercase() {
            name.push('_');
            name.push(c.to_ascii_lowercase());
        } else {
            name.push(c);
        }
    }
    name
}

#[cfg(test)]
mod issue_tests {
    use super::*;

    #[test]
    fn upgrades_only_tracked_brief_fields_and_placeholders() {
        let raw = r#"schema = 5
id = 'm'
slug = 'm'
title = 'M'
rev = 1
[[input_card]]
id = 'input'
title = 'Input'
inputs = [{ name = 'issue' }]
[[step]]
id = 's'
title = 'S'
formation = 'solo'
[step.brief]
work = 'abc-1'
goal = 'input {issue}, tracked {bead}, literal {work}, escaped {{bead}}'
"#;
        let result = upgrade_text(raw, DocumentKind::Relay, |_, _, _| None)
            .unwrap()
            .unwrap();
        let relay = Relay::parse(&result).unwrap();
        let brief = relay.steps[0].brief.as_ref().unwrap();
        assert_eq!(brief.issue, "abc-1");
        let input = ahjo_relay_model::RunInput {
            name: "issue".into(),
            kind: "text".into(),
            value: "chosen".into(),
        };
        assert_eq!(
            crate::run_inputs::substitute_run_inputs(
                &brief.goal,
                &relay.input_cards[0].inputs,
                &[input],
                "x-1"
            ),
            "input chosen, tracked x-1, literal {work}, escaped {bead}"
        );
        assert_eq!(
            brief.goal,
            "input {issue}, tracked {issue.ref}, literal {work}, escaped {{bead}}"
        );
        assert!(
            upgrade_text(&result, DocumentKind::Relay, |_, _, _| None)
                .unwrap()
                .is_none()
        );
    }
}
