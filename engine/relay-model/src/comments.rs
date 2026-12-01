//! Comments and annotations on a relay, its cards and wires. They are read
//! and translated into briefs, staffing and wires; they never run.
//!
//! `<slug>.comments.toml` is schema 5: `relay_id`, `rev`, and one
//! `[[comment]]` per comment or annotation, each with its `kind`, what it is
//! `on` (`relay` for the relay itself, a card id, a wire id, or a step's
//! seat or port as `<step id>:<seat or port id>`) and its
//! `[[comment.reply]]`s, oldest first; the first reply is what was said.
//! A comment (kind `change`) asks for a change and is open until a reply
//! `resolves` it with what was done; a later reply opens it again. An
//! annotation (kind `annotation`) explains the shape and is never open.

use serde::{Deserialize, Deserializer, Serialize};

use ahjo_core::Error;

use crate::CommentKind;

pub const COMMENTS_SCHEMA: i64 = 5;
/// What a remark on the relay itself is on.
pub const ON_RELAY: &str = "relay";
/// The most one reply may say.
pub const MAX_REPLY_BYTES: usize = 64 * 1024;
const MAX_COMMENTS_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub struct Comments {
    pub schema: i64,
    pub relay_id: String,
    pub rev: i64,
    #[serde(deserialize_with = "timestamp")]
    pub updated_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub updated_by: String,
    /// Every comment and annotation, oldest first.
    #[serde(rename = "comment")]
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub struct Comment {
    pub id: String,
    pub kind: CommentKind,
    /// What it is on: see [`crate::Relay::anchors`].
    pub on: String,
    #[serde(rename = "reply")]
    pub replies: Vec<Reply>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub struct Reply {
    pub id: String,
    /// `human:<name>` or `agent:<name>`.
    pub author: String,
    #[serde(deserialize_with = "timestamp")]
    pub created_at: String,
    #[serde(
        deserialize_with = "optional_timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<String>,
    pub text: String,
    /// This reply resolves its comment: what was done about it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resolves: bool,
}

impl Comment {
    /// A comment asking for a change that no reply has resolved since it
    /// was last answered; an annotation is never open.
    pub fn open(&self) -> bool {
        self.kind == CommentKind::Change && !self.replies.last().is_some_and(|reply| reply.resolves)
    }
}

impl Comments {
    /// No comments yet for a relay.
    pub fn empty(relay_id: &str) -> Comments {
        Comments {
            schema: COMMENTS_SCHEMA,
            relay_id: relay_id.to_owned(),
            ..Comments::default()
        }
    }

    pub fn parse(text: &str) -> Result<Comments, Error> {
        let invalid = |message| Error::new("invalid_definition_source", message);
        let comments: Comments = toml::from_str(text).map_err(|err| invalid(err.to_string()))?;
        if comments.schema != COMMENTS_SCHEMA {
            return Err(Error::new(
                "unsupported_schema",
                format!("comments schema {}", comments.schema),
            ));
        }
        if comments.relay_id.trim().is_empty() || comments.rev < 1 || comments.updated_at.is_empty()
        {
            return Err(invalid("invalid relay comments metadata".to_owned()));
        }
        let mut seen = std::collections::HashSet::new();
        let mut size = 0;
        for comment in &comments.comments {
            if comment.id.trim().is_empty() || !seen.insert(&comment.id) {
                return Err(invalid(format!(
                    "comment id {:?} is missing or repeated",
                    comment.id
                )));
            }
            if comment.on.trim().is_empty() {
                return Err(invalid(format!("comment {:?} is on nothing", comment.id)));
            }
            if comment.replies.is_empty() {
                return Err(invalid(format!("comment {:?} says nothing", comment.id)));
            }
            for reply in &comment.replies {
                if reply.id.trim().is_empty() || !seen.insert(&reply.id) {
                    return Err(invalid(format!(
                        "reply id {:?} is missing or repeated",
                        reply.id
                    )));
                }
                if !valid_author(&reply.author) {
                    return Err(invalid(format!(
                        "reply {:?} is by {:?}, which is not human:<name> or agent:<name>",
                        reply.id, reply.author
                    )));
                }
                if reply.created_at.is_empty() {
                    return Err(invalid(format!("reply {:?} has no time", reply.id)));
                }
                if reply.text.len() > MAX_REPLY_BYTES {
                    return Err(invalid(format!(
                        "reply {:?} is larger than 64 KiB",
                        reply.id
                    )));
                }
                if reply.resolves && comment.kind == CommentKind::Annotation {
                    return Err(invalid(format!(
                        "reply {:?} resolves an annotation, which is never open",
                        reply.id
                    )));
                }
                size += reply.author.len() + reply.text.len();
            }
        }
        if size > MAX_COMMENTS_BYTES {
            return Err(invalid("the comments are larger than 512 KiB".to_owned()));
        }
        Ok(comments)
    }

    /// The comments and annotations on one thing, oldest first.
    pub fn on<'a>(&'a self, on: &'a str) -> impl Iterator<Item = &'a Comment> {
        self.comments.iter().filter(move |comment| comment.on == on)
    }

    /// How many comments are open.
    pub fn open(&self) -> usize {
        self.comments
            .iter()
            .filter(|comment| comment.open())
            .count()
    }

    pub fn comment(&self, id: &str) -> Option<&Comment> {
        self.comments.iter().find(|comment| comment.id == id)
    }
}

impl crate::Relay {
    /// Everything a comment can be on: `relay`, each card and wire by id,
    /// and each step's seats and ports as `<step id>:<seat or port id>`.
    pub fn anchors(&self) -> Vec<String> {
        let mut anchors = vec![ON_RELAY.to_owned()];
        anchors.extend(self.input_cards.iter().map(|card| card.id.clone()));
        for step in &self.steps {
            anchors.push(step.id.clone());
            let parts = (step.seats.iter().map(|seat| &seat.id))
                .chain(step.inputs.iter().map(|port| &port.id))
                .chain(step.outputs.iter().map(|port| &port.id));
            anchors.extend(parts.map(|part| format!("{}:{part}", step.id)));
        }
        anchors.extend(self.gates.iter().map(|card| card.id.clone()));
        anchors.extend(self.ends.iter().map(|card| card.id.clone()));
        anchors.extend(self.limits.iter().map(|card| card.id.clone()));
        anchors.extend(self.wires.iter().map(|wire| wire.id.clone()));
        anchors
    }

    /// What a comment is on, in words: a card's name, `Step · Seat` for a
    /// seat or port, `From → To` for a wire.
    pub fn anchor_name(&self, on: &str) -> String {
        if let Some(wire) = self.wires.iter().find(|wire| wire.id == on) {
            let card = |end: &str| self.card_name(anchor_card(end)).to_owned();
            return format!("{} → {}", card(&wire.from), card(&wire.to));
        }
        let Some((card, part)) = on.split_once(':') else {
            return self.card_name(on).to_owned();
        };
        let label = (self.step(card).into_iter())
            .flat_map(|step| {
                (step.seats.iter().map(|seat| (&seat.id, &seat.label)))
                    .chain(step.inputs.iter().map(|port| (&port.id, &port.label)))
                    .chain(step.outputs.iter().map(|port| (&port.id, &port.label)))
            })
            .find(|(id, label)| id.as_str() == part && !label.trim().is_empty())
            .map_or(part, |(_, label)| label.as_str());
        format!("{} · {label}", self.card_name(card))
    }
}

/// The card a comment on `on` belongs to: the step of a seat or port, or
/// `on` itself.
pub fn anchor_card(on: &str) -> &str {
    on.split_once(':').map_or(on, |(card, _)| card)
}

/// `human:` or `agent:`, then a letter or digit and letters, digits or `._@-`.
pub fn valid_author(author: &str) -> bool {
    let Some(name) = author
        .strip_prefix("human:")
        .or_else(|| author.strip_prefix("agent:"))
    else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "._@-".contains(c))
}

/// An RFC 3339 time with an offset, written as a TOML datetime or a string.
fn timestamp<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Datetime(toml::value::Datetime),
        Text(String),
    }
    let written = match Written::deserialize(deserializer)? {
        Written::Datetime(datetime) => datetime.to_string(),
        Written::Text(text) => text,
    };
    let datetime: toml::value::Datetime = (written.parse())
        .map_err(|_| serde::de::Error::custom(format!("{written:?} is not an RFC 3339 time")))?;
    if datetime.date.is_none() || datetime.time.is_none() || datetime.offset.is_none() {
        return Err(serde::de::Error::custom(format!(
            "{written:?} needs a date, a time and an offset"
        )));
    }
    Ok(written)
}

fn optional_timestamp<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    timestamp(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMENTS: &str = r#"schema = 5
relay_id = "rel_a"
rev = 1
updated_at = "2026-09-09T00:00:00Z"

[[comment]]
id = "cmt_1"
kind = "annotation"
on = "relay"

[[comment.reply]]
id = "rpl_1"
author = "agent:archon"
created_at = "2026-09-09T00:00:00Z"
text = "The whole relay"

[[comment]]
id = "cmt_2"
kind = "change"
on = "stp_plan"

[[comment.reply]]
id = "rpl_2"
author = "human:ui"
created_at = 2026-09-10T08:00:00+03:00
edited_at = 2026-09-10T09:00:00Z
text = "This step"

[[comment]]
id = "cmt_3"
kind = "change"
on = "stp_plan"

[[comment.reply]]
id = "rpl_3"
author = "human:ui"
created_at = 2026-09-10T08:00:00+03:00
text = "Also this"

[[comment.reply]]
id = "rpl_4"
author = "agent:claude-7"
created_at = 2026-09-10T08:10:00+03:00
text = "Done"
resolves = true
"#;

    #[test]
    fn two_comments_on_one_step_resolve_alone_and_an_annotation_is_never_open() {
        let comments = Comments::parse(COMMENTS).unwrap();
        let on_step: Vec<_> = comments.on("stp_plan").collect();
        assert_eq!(on_step.len(), 2);
        assert!(on_step[0].open());
        assert!(!on_step[1].open());
        assert_eq!(
            on_step[0].replies[0].edited_at.as_deref(),
            Some("2026-09-10T09:00:00Z")
        );
        assert!(!comments.comment("cmt_1").unwrap().open());
        assert_eq!(comments.open(), 1);
    }

    #[test]
    fn comments_refuse_bad_entries() {
        for (from, to) in [
            ("author = \"agent:archon\"", "author = \"operator\""),
            ("id = \"rpl_2\"", "id = \"rpl_1\""),
            ("id = \"cmt_2\"", "id = \"rpl_1\""),
            (
                "created_at = 2026-09-10T08:10:00+03:00",
                "created_at = \"yesterday\"",
            ),
            ("schema = 5", "schema = 4"),
            (
                "kind = \"change\"\non = \"stp_plan\"",
                "kind = \"thread\"\non = \"stp_plan\"",
            ),
            (
                "text = \"This step\"",
                "text = \"This step\"\ncolour = \"red\"",
            ),
            (
                "text = \"The whole relay\"",
                "text = \"The whole relay\"\nresolves = true",
            ),
        ] {
            let changed = COMMENTS.replacen(from, to, 1);
            assert_ne!(changed, COMMENTS, "{from}");
            assert!(Comments::parse(&changed).is_err(), "{to}");
        }
    }
}
