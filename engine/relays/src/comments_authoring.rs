//! Comments, annotations and their replies, protected by a comments ETag.
//! Each reply belongs to whoever wrote it.
use crate::{Error, Store};
use ahjo_relay_model::{
    COMMENTS_SCHEMA, Comment, CommentKind, CommentPatch, Comments, CommentsEdit, Reply,
};

impl Store {
    pub fn comments_edit(&self, selector: &str) -> Result<CommentsEdit, Error> {
        let scope = crate::write::locks(self.root(), "scope");
        let _reference_guard = scope.references.read().unwrap_or_else(|e| e.into_inner());
        let slug = self.resolve(selector)?;
        let locks = crate::write::locks(self.root(), &format!("relay:{slug}"));
        let _document_guard = locks.document.lock().unwrap_or_else(|e| e.into_inner());
        if self.resolve(selector)? != slug {
            return Err(Error::new("conflict", "relay selector changed"));
        }
        self.comments_edit_locked(&slug)
    }

    fn comments_edit_locked(&self, slug: &str) -> Result<CommentsEdit, Error> {
        let relay = self.read_relay(slug)?;
        let empty = || CommentsEdit {
            comments: Comments::empty(&relay.id),
            etag: "*".into(),
        };
        match crate::links::read_definition(&self.comments_path(slug)) {
            Ok(raw) => {
                let comments = Comments::parse(&raw)?;
                if comments.relay_id == relay.id {
                    Ok(CommentsEdit {
                        comments,
                        etag: crate::authoring::etag(&raw),
                    })
                } else {
                    Ok(empty())
                }
            }
            Err(error) if error.code == "not_found" => Ok(empty()),
            Err(e) => Err(e),
        }
    }

    pub fn patch_comments(
        &self,
        selector: &str,
        expected_etag: &str,
        patch: CommentPatch,
    ) -> Result<CommentsEdit, Error> {
        let scope = crate::write::locks(self.root(), "scope");
        let _reference_guard = scope.references.read().unwrap_or_else(|e| e.into_inner());
        let slug = self.resolve(selector)?;
        let locks = crate::write::locks(self.root(), &format!("relay:{slug}"));
        let _document_guard = locks.document.lock().unwrap_or_else(|e| e.into_inner());
        if self.resolve(selector)? != slug {
            return Err(Error::new("conflict", "relay selector changed"));
        }
        let relay = self.read_relay(&slug)?;
        let current = self.comments_edit_locked(&slug)?;
        let (by, text) = match &patch {
            CommentPatch::Add { by, text, .. }
            | CommentPatch::Reply { by, text, .. }
            | CommentPatch::Edit { by, text, .. } => (by.trim().to_owned(), Some(text.len())),
            CommentPatch::Delete { by, .. } => (by.trim().to_owned(), None),
        };
        let by = by.as_str();
        let blank = match &patch {
            CommentPatch::Add { text, .. }
            | CommentPatch::Reply { text, .. }
            | CommentPatch::Edit { text, .. } => text.trim().is_empty(),
            CommentPatch::Delete { .. } => false,
        };
        if !ahjo_relay_model::valid_author(by) || blank {
            return Err(Error::new(
                "invalid_comment_patch",
                "invalid author or empty text",
            ));
        }
        if text.is_some_and(|len| len > 64 * 1024) {
            return Err(Error::new("comment_too_large", "a reply exceeds 64 KiB"));
        }
        if expected_etag.is_empty() {
            return Err(Error::new(
                "precondition_required",
                "comments ETag is required",
            ));
        }
        if expected_etag != current.etag {
            return Err(Error::new("conflict", "comments changed"));
        }
        let now = crate::authoring::now()?;
        let mut comments = current.comments.clone();
        let find = |comments: &mut Comments, id: &str| -> Result<usize, Error> {
            (comments.comments.iter())
                .position(|comment| comment.id == id)
                .ok_or_else(|| {
                    Error::new(
                        "not_found",
                        format!("no comment {id:?}; relay list-comments lists them"),
                    )
                })
        };
        let own = |comment: &Comment, id: &str, by: &str| -> Result<usize, Error> {
            let at = (comment.replies.iter())
                .position(|reply| reply.id == id)
                .ok_or_else(|| {
                    Error::new(
                        "not_found",
                        format!("no reply {id:?} on comment {:?}", comment.id),
                    )
                })?;
            if comment.replies[at].author != by {
                return Err(Error::new(
                    "comment_author_mismatch",
                    "that reply belongs to someone else; reply rather than rewrite it",
                ));
            }
            Ok(at)
        };
        match patch {
            CommentPatch::Add { kind, on, text, .. } => {
                let on = match on.trim() {
                    "" => ahjo_relay_model::ON_RELAY,
                    on => on,
                };
                // A comment goes on the relay, a card, or a wire.
                if on != ahjo_relay_model::ON_RELAY
                    && !relay.input_cards.iter().any(|n| n.id == on)
                    && relay.step(on).is_none()
                    && relay.gate(on).is_none()
                    && relay.end(on).is_none()
                    && !relay.limits.iter().any(|n| n.id == on)
                    && !relay.wires.iter().any(|n| n.id == on)
                {
                    return Err(Error::new(
                        "not_found",
                        format!("nothing {on:?} to comment on"),
                    ));
                }
                comments.comments.push(Comment {
                    id: crate::authoring::id("cmt")?,
                    kind,
                    on: on.into(),
                    replies: vec![reply(by, &now, text, false)?],
                });
            }
            CommentPatch::Reply {
                to, text, resolves, ..
            } => {
                let at = find(&mut comments, &to)?;
                let comment = &mut comments.comments[at];
                if resolves && comment.kind == CommentKind::Annotation {
                    return Err(Error::new(
                        "bad_request",
                        format!(
                            "{to:?} is an annotation, which is never open; reply to it instead"
                        ),
                    ));
                }
                comment.replies.push(reply(by, &now, text, resolves)?);
            }
            CommentPatch::Edit {
                comment, id, text, ..
            } => {
                let at = find(&mut comments, &comment)?;
                let comment = &mut comments.comments[at];
                let reply = own(comment, &id, by)?;
                let reply = &mut comment.replies[reply];
                if reply.text == text {
                    return Ok(current);
                }
                reply.text = text;
                reply.edited_at = Some(now.clone());
            }
            CommentPatch::Delete { comment, id, .. } => {
                let at = find(&mut comments, &comment)?;
                let reply = own(&comments.comments[at], &id, by)?;
                comments.comments[at].replies.remove(reply);
                if comments.comments[at].replies.is_empty() {
                    comments.comments.remove(at);
                }
            }
        }
        comments.schema = COMMENTS_SCHEMA;
        comments.relay_id = relay.id.clone();
        comments.rev = current.comments.rev + 1;
        comments.updated_at = now;
        comments.updated_by = by.into();
        let raw = render(&comments)?;
        let comments = Comments::parse(&raw)?;
        let path = self.comments_path(&slug);
        if current.etag == "*" && std::fs::symlink_metadata(&path).is_ok() {
            let archive = path.with_file_name(format!(
                "{slug}.comments.toml.deleted-{}",
                crate::authoring::id("archive")?
            ));
            std::fs::rename(&path, archive).map_err(crate::error::io)?;
        }
        crate::write::atomic(&path, raw.as_bytes()).map_err(crate::error::io)?;
        Ok(CommentsEdit {
            comments,
            etag: crate::authoring::etag(&raw),
        })
    }
}

fn reply(by: &str, at: &str, text: String, resolves: bool) -> Result<Reply, Error> {
    Ok(Reply {
        id: crate::authoring::id("rpl")?,
        author: by.into(),
        created_at: at.into(),
        edited_at: None,
        text,
        resolves,
    })
}

/// The file as people read it: each comment a `[[comment]]` table and its
/// replies `[[comment.reply]]` tables under it.
fn render(comments: &Comments) -> Result<String, Error> {
    let mut doc = toml_edit::ser::to_document(comments)
        .map_err(|e| Error::new("invalid_definition", e.to_string()))?;
    crate::write::table_arrays(&mut doc, &["comment"]);
    if let Some(tables) = doc
        .get_mut("comment")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
    {
        for comment in tables.iter_mut() {
            let Some(replies) = comment.get("reply").and_then(toml_edit::Item::as_array) else {
                continue;
            };
            let mut nested = toml_edit::ArrayOfTables::new();
            for reply in replies.iter().filter_map(toml_edit::Value::as_inline_table) {
                nested.push(reply.clone().into_table());
            }
            comment.insert("reply", toml_edit::Item::ArrayOfTables(nested));
        }
    }
    Ok(doc.to_string())
}
