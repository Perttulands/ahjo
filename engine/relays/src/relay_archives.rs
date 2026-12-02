//! Relay definition, layout and comment archives. Removing an archived
//! symlink unlinks it and never removes its target.
use crate::{Error, Store};
use ahjo_relay_model::{Comments, Relay, RelayArchive};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) fn check_archive_id(id: &str) -> Result<(), Error> {
    let suffix = id.strip_prefix("archive_").unwrap_or("");
    if suffix.is_empty()
        || suffix.len() > 64
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(Error::new(
            "invalid_name",
            format!("relay archive id {id:?}"),
        ));
    }
    Ok(())
}
fn archived_relay_id(store: &Store, slug: &str, archive_id: &str) -> Option<String> {
    let path = store
        .root()
        .join("relays")
        .join(format!("{slug}.relay.toml.deleted-{archive_id}"));
    let raw = crate::links::read_definition(&path).ok()?;
    let upgraded = crate::document_migrate::upgrade_text(
        &raw,
        crate::document_migrate::DocumentKind::Relay,
        |_, _, id| store.saved_agents().read(id).ok(),
    )
    .ok()?;
    Relay::parse(upgraded.as_deref().unwrap_or(&raw))
        .ok()
        .map(|relay| relay.id)
}
/// An old delete left comments at the live path. Claim them only when exactly one
/// readable archived definition has the same relay ID and no live relay
/// owns that ID. An unreadable definition makes ownership ambiguous.
fn legacy_owner(store: &Store, archive: &RelayArchive, all: &[RelayArchive]) -> bool {
    if !archive.relay {
        return false;
    }
    let path = store.comments_path(&archive.slug);
    let Some(comments) = crate::links::read_definition(&path)
        .ok()
        .and_then(|raw| Comments::parse(&raw).ok())
    else {
        return false;
    };
    let live = store
        .root()
        .join("relays")
        .join(format!("{}.relay.toml", archive.slug));
    match crate::links::read_definition(&live) {
        Ok(raw) => match Relay::parse(&raw) {
            Ok(relay) if relay.id != comments.relay_id => (),
            _ => return false,
        },
        Err(error) if error.code == "not_found" => (),
        Err(_) => return false,
    }
    let mut owners = Vec::new();
    for candidate in all
        .iter()
        .filter(|other| other.slug == archive.slug && other.relay)
    {
        let Some(id) = archived_relay_id(store, &candidate.slug, &candidate.archive_id) else {
            return false;
        };
        if id == comments.relay_id {
            owners.push(candidate.archive_id.as_str());
        }
    }
    owners.as_slice() == [archive.archive_id.as_str()]
}

/// Archive as one operation where possible; if a rename fails, restore every
/// earlier move. Any component that could not be rolled back remains listable.
pub(crate) fn move_archives(moves: Vec<(PathBuf, PathBuf)>) -> Result<(), Error> {
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (source, destination) in moves {
        if let Err(error) = std::fs::rename(&source, &destination) {
            let mut failures = Vec::new();
            for (original, archived) in moved.into_iter().rev() {
                if let Err(rollback) = std::fs::rename(&archived, &original) {
                    failures.push(format!("{}: {rollback}", original.display()));
                }
            }
            if !failures.is_empty() {
                return Err(Error::new(
                    "io",
                    format!(
                        "archive failed: {error}; rollback failed for {}",
                        failures.join(", ")
                    ),
                ));
            }
            return Err(crate::error::io(error));
        }
        moved.push((source, destination));
    }
    Ok(())
}

impl Store {
    /// List the independently archived files, including orphan components.
    /// Active legacy comments are associated only when ownership is provable.
    pub fn relay_archives(&self) -> Result<Vec<RelayArchive>, Error> {
        let mut found = BTreeMap::<(String, String), RelayArchive>::new();
        for (folder, marker) in [
            ("relays", ".relay.toml.deleted-"),
            ("layout", ".layout.toml.deleted-"),
            ("comments", ".comments.toml.deleted-"),
        ] {
            let dir = self.root().join(folder);
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(crate::error::io(err)),
            };
            for entry in entries {
                let entry = entry.map_err(crate::error::io)?;
                let name = entry.file_name();
                let Some((slug, id)) = name.to_str().and_then(|name| name.rsplit_once(marker))
                else {
                    continue;
                };
                if crate::store::check_slug(slug).is_err() || check_archive_id(id).is_err() {
                    continue;
                }
                let archive =
                    found
                        .entry((slug.into(), id.into()))
                        .or_insert_with(|| RelayArchive {
                            slug: slug.into(),
                            archive_id: id.into(),
                            relay: false,
                            layout: false,
                            comments: false,
                            retained_comments: false,
                        });
                match folder {
                    "relays" => archive.relay = true,
                    "layout" => archive.layout = true,
                    "comments" => archive.comments = true,
                    _ => unreachable!(),
                }
            }
        }
        let mut archives: Vec<_> = found.into_values().collect();
        let all = archives.clone();
        for archive in &mut archives {
            archive.retained_comments = legacy_owner(self, archive, &all);
        }
        Ok(archives)
    }

    /// Remove only the named archived files and any proven legacy comments.
    /// A partial failure remains discoverable and retryable. Live
    /// definitions, unrelated comments and runs are never removed.
    pub fn remove_relay_archive(
        &self,
        slug: &str,
        archive_id: &str,
    ) -> Result<RelayArchive, Error> {
        crate::store::check_slug(slug)?;
        check_archive_id(archive_id)?;
        let scope = crate::write::locks(self.root(), "scope");
        let _reference_guard = scope.references.read().unwrap_or_else(|e| e.into_inner());
        let locks = crate::write::locks(self.root(), &format!("relay:{slug}"));
        let _document_guard = locks.document.lock().unwrap_or_else(|e| e.into_inner());
        let archive = self
            .relay_archives()?
            .into_iter()
            .find(|archive| archive.slug == slug && archive.archive_id == archive_id)
            .ok_or_else(|| {
                Error::new(
                    "not_found",
                    format!("relay archive {slug:?} {archive_id:?}"),
                )
            })?;
        let remove = |path: &Path| -> Result<bool, Error> {
            match std::fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(err) => Err(crate::error::io(err)),
            }
        };
        // Remove legacy comments while the definition that proves ownership
        // still exists. If a later removal fails, the remaining parts stay
        // listed.
        let retained_comments = if archive.retained_comments {
            remove(&self.comments_path(slug))?
        } else {
            false
        };
        let comments = remove(
            &self
                .root()
                .join("comments")
                .join(format!("{slug}.comments.toml.deleted-{archive_id}")),
        )?;
        let layout = remove(
            &self
                .root()
                .join("layout")
                .join(format!("{slug}.layout.toml.deleted-{archive_id}")),
        )?;
        let relay = remove(
            &self
                .root()
                .join("relays")
                .join(format!("{slug}.relay.toml.deleted-{archive_id}")),
        )?;
        Ok(RelayArchive {
            slug: slug.into(),
            archive_id: archive_id.into(),
            relay,
            layout,
            comments,
            retained_comments,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_later_archive_move_restores_the_earlier_comments() {
        let dir =
            std::env::temp_dir().join(format!("ahjo-archive-rollback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let comments = dir.join("live.comments.toml");
        let archived = dir.join("comments.deleted");
        let missing = dir.join("missing-layout");
        std::fs::write(&comments, "comments").unwrap();
        assert!(
            super::move_archives(vec![
                (comments.clone(), archived.clone()),
                (missing, dir.join("layout.deleted"))
            ])
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(&comments).unwrap(), "comments");
        assert!(!archived.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
