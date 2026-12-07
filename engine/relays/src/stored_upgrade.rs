//! At node start every relay, layout and comments file the node keeps is
//! brought to the current schema, as reading it would (`links`), so a
//! reader going to the files finds today's shape: the live ones, the
//! archived (`.deleted-*`) ones and every kept revision in `history`.
//!
//! An upgrade keeps the old file (`<file>.bak`, with its `.ahjo-migration`
//! marker naming the build that upgraded it and what it wrote) until a
//! start of another build, which has outlived it and drops the copy. A
//! restart of the same build keeps it. Until then `ahjo upgrade` can put
//! each copy back ([`put_back`]) when the new build fails its health check,
//! so the build it returns to reads its own files; a file changed since its
//! upgrade is not put back, and is named. A file that will not upgrade
//! stays as it was, with its copy, and is answered to the caller, which
//! says so where the host's health is read.

use std::path::{Path, PathBuf};

use crate::document_migrate::{DocumentKind, upgrade_document};
use crate::{Error, Store};

const STORED: [(&str, &str, DocumentKind); 3] = [
    ("relays", ".relay.toml", DocumentKind::Relay),
    ("layout", ".layout.toml", DocumentKind::Layout),
    ("comments", ".comments.toml", DocumentKind::Comments),
];

/// A stored file that did not upgrade, and why.
#[derive(Debug)]
pub struct NotUpgraded {
    pub path: PathBuf,
    pub error: Error,
}

impl std::fmt::Display for NotUpgraded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} stays as it was, and so does its old copy: {}",
            self.path.display(),
            self.error.message
        )
    }
}

/// Upgrades the documents of `store`, answering those that would not.
pub(crate) fn upgrade(store: &Store, build: &str) -> Vec<NotUpgraded> {
    let (files, mut stuck) = stored(store.root());
    for (path, kind) in files {
        if let Err(error) = upgrade_one(store, &path, kind, build) {
            stuck.push(NotUpgraded { path, error });
        }
    }
    stuck
}

/// Puts back the old copy of every document an upgrade kept one of,
/// answering the files put back.
pub(crate) fn put_back(root: &Path) -> Result<Vec<PathBuf>, Error> {
    let (files, stuck) = stored(root);
    if let Some(first) = stuck.into_iter().next() {
        return Err(first.error);
    }
    let (mut back, mut refused) = (Vec::new(), Vec::new());
    for (path, _) in files {
        match crate::write::put_back(&path) {
            Ok(true) => back.push(path),
            Ok(false) => {}
            Err(error) => refused.push(format!("{}: {error}", path.display())),
        }
    }
    if refused.is_empty() {
        Ok(back)
    } else {
        Err(Error::new(
            "io",
            format!(
                "{} put back, {} not: {}",
                back.len(),
                refused.len(),
                refused.join("; ")
            ),
        ))
    }
}

/// Every stored document under `root` with its kind, and the folders that
/// could not be listed.
fn stored(root: &Path) -> (Vec<(PathBuf, DocumentKind)>, Vec<NotUpgraded>) {
    let (mut files, mut stuck) = (Vec::new(), Vec::new());
    for (folder, suffix, kind) in STORED {
        let folder = root.join(folder);
        let archived = format!("{suffix}.deleted-");
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                stuck.push(unlisted(folder, error));
                continue;
            }
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let live = name.strip_suffix(suffix).is_some();
            let deleted = name
                .rsplit_once(archived.as_str())
                .is_some_and(|(_, id)| crate::relay_archives::check_archive_id(id).is_ok());
            if live || deleted {
                files.push((entry.path(), kind));
            }
        }
    }
    match crate::relay_history::every_file(root) {
        Ok(kept) => files.extend(kept.into_iter().map(|path| (path, DocumentKind::Relay))),
        Err(error) => stuck.push(NotUpgraded {
            path: root.join("history"),
            error,
        }),
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    (files, stuck)
}

fn unlisted(folder: PathBuf, error: std::io::Error) -> NotUpgraded {
    NotUpgraded {
        error: Error::new("io", format!("it could not be listed: {error}")),
        path: folder,
    }
}

fn upgrade_one(store: &Store, path: &Path, kind: DocumentKind, build: &str) -> Result<(), Error> {
    let lock = crate::write::file_lock(path);
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    // A copy another build's upgrade kept is one this build has outlived:
    // it started, so it is not the build an upgrade returns to. A copy
    // this build kept stays, so a restart after a crash (systemd starts a
    // failed node again) leaves the copies for `ahjo upgrade` to put back.
    if crate::write::backup_build(path)
        .map_err(crate::error::io)?
        .is_some_and(|kept_by| kept_by.is_empty() || kept_by != build)
    {
        crate::write::remove_backup(path).map_err(crate::error::io)?;
    }
    let text = crate::links::read_raw(path)?;
    let created = matches!(kind, DocumentKind::Comments)
        .then(|| crate::links::relay_created(path))
        .flatten();
    let agents = store.saved_agents();
    let upgraded = upgrade_document(
        &text,
        kind,
        |_, _, id| agents.read(id).ok(),
        created.as_deref(),
    )?;
    match upgraded {
        None => kind.validate(&text),
        Some(upgraded) => {
            kind.validate(&upgraded)?;
            crate::write::publish_upgrade(path, text.as_bytes(), upgraded.as_bytes(), build)
                .map_err(crate::error::io)
        }
    }
}
