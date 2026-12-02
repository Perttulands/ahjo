//! At node start every relay, layout and comments file the node keeps is
//! brought to the current schema, as reading it would (`links`), so a
//! reader going to the files finds today's shape. The copy an upgrade kept
//! of the old file (`<file>.bak`, with its `.ahjo-migration` marker) is
//! removed once the file reads as current. A file that will not upgrade
//! stays as it was, with its copy, and is listed as broken.

use std::path::Path;

use crate::Error;
use crate::document_migrate::{DocumentKind, upgrade_document};

const STORED: [(&str, &str, DocumentKind); 3] = [
    ("relays", ".relay.toml", DocumentKind::Relay),
    ("layout", ".layout.toml", DocumentKind::Layout),
    ("comments", ".comments.toml", DocumentKind::Comments),
];

/// Upgrades the documents under `root`, the node's relay folder.
pub(crate) fn upgrade(root: &Path) {
    for (folder, suffix, kind) in STORED {
        let folder = root.join(folder);
        let names = match crate::links::list_names(&folder, suffix) {
            Ok(names) => names,
            Err(error) => {
                eprintln!("ahjo: could not list {}: {error}", folder.display());
                continue;
            }
        };
        for name in names {
            let path = folder.join(format!("{name}{suffix}"));
            if let Err(error) = upgrade_one(&path, kind) {
                eprintln!(
                    "ahjo: {} stays as it was, and so does its old copy: {error}",
                    path.display()
                );
            }
        }
    }
}

fn upgrade_one(path: &Path, kind: DocumentKind) -> Result<(), Error> {
    crate::links::read_definition(path)?;
    let lock = crate::write::file_lock(path);
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    let text = std::fs::read_to_string(path).map_err(crate::error::io)?;
    if upgrade_document(&text, kind, |_, _, _| None, None)?.is_some() {
        return Err(Error::new(
            "upgrade_failed",
            "it still reads as an older schema",
        ));
    }
    kind.validate(&text)?;
    crate::write::remove_backup(path).map_err(crate::error::io)
}
