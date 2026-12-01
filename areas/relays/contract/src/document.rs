//! A relay's comments and annotations as the comment commands carry them.
use crate::{Comment, CommentKind, Comments, Reply};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct CommentsDocument {
    pub relay_id: String,
    pub rev: i64,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated_by: String,
    /// Every comment and annotation, oldest first.
    pub comments: Vec<CommentShown>,
    pub etag: String,
}

/// A comment or annotation, and whether it is open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct CommentShown {
    pub id: String,
    pub kind: CommentKind,
    /// `relay`, a card id or a wire id.
    pub on: String,
    /// A comment no reply has resolved since; an annotation never is.
    pub open: bool,
    pub replies: Vec<Reply>,
}

impl From<Comment> for CommentShown {
    fn from(comment: Comment) -> Self {
        Self {
            open: comment.open(),
            id: comment.id,
            kind: comment.kind,
            on: comment.on,
            replies: comment.replies,
        }
    }
}

impl CommentsDocument {
    pub fn from_comments(comments: Comments, etag: String) -> Self {
        Self {
            relay_id: comments.relay_id,
            rev: comments.rev,
            updated_at: if comments.updated_at.is_empty() {
                "0001-01-01T00:00:00Z".into()
            } else {
                comments.updated_at
            },
            updated_by: comments.updated_by,
            comments: comments.comments.into_iter().map(Into::into).collect(),
            etag,
        }
    }

    /// The comments and annotations on one thing, oldest first.
    pub fn on<'a>(&'a self, on: &'a str) -> impl Iterator<Item = &'a CommentShown> {
        self.comments.iter().filter(move |comment| comment.on == on)
    }

    /// The comments and annotations on a card and on its seats and ports,
    /// oldest first; for anything else, those on it.
    pub fn on_card<'a>(&'a self, card: &'a str) -> impl Iterator<Item = &'a CommentShown> {
        (self.comments.iter()).filter(move |comment| crate::anchor_card(&comment.on) == card)
    }

    /// Every reply on a card, its seats and its ports, with the comment it
    /// answers, oldest comment first.
    pub fn replies_on<'a>(
        &'a self,
        card: &'a str,
    ) -> impl Iterator<Item = (&'a CommentShown, &'a Reply)> {
        self.on_card(card)
            .flat_map(|comment| comment.replies.iter().map(move |reply| (comment, reply)))
    }

    /// Whether a card has comments asking for a change and every one of
    /// them is resolved. Annotations alone never make it done.
    pub fn resolved_on(&self, card: &str) -> bool {
        let mut changes = self
            .on_card(card)
            .filter(|comment| comment.kind == CommentKind::Change)
            .peekable();
        changes.peek().is_some() && changes.all(|comment| !comment.open)
    }

    /// The comment a reply is in.
    pub fn comment_of(&self, reply: &str) -> Option<&CommentShown> {
        (self.comments.iter()).find(|comment| comment.replies.iter().any(|r| r.id == reply))
    }
}
