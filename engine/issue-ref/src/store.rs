//! What a node reads of a project's Beads store without running `bd`.
//! The issue area reads a store again only after it changed, and the
//! terminals area its project's name and status, so both use this.

use std::path::Path;

/// What changes whenever the store does, so a watched store is read again
/// only after a write: the Dolt manifests of its databases, embedded
/// (`.beads/embeddeddolt/<db>`) or kept by a local Dolt server
/// (`.beads/dolt/<db>`). Any other layout, such as a store served from
/// elsewhere, has no marker Ahjo can read cheaply: the error says why, and
/// the store is then read only when watching starts or on request.
///
/// The marker is the manifests' bytes, about 150 each, not their file
/// times: `bd list` rewrites a manifest with the same bytes on every read,
/// so a time or inode would move with Ahjo's own reads.
pub fn marker(folder: &str) -> Result<Vec<u8>, String> {
    let beads = Path::new(folder).join(".beads");
    let mut manifests = Vec::new();
    for layout in ["embeddeddolt", "dolt"] {
        let Ok(databases) = std::fs::read_dir(beads.join(layout)) else {
            continue;
        };
        for database in databases.flatten() {
            let manifest = database.path().join(".dolt/noms/manifest");
            if manifest.is_file() {
                manifests.push(manifest);
            }
        }
    }
    if manifests.is_empty() {
        return Err(format!(
            "no Dolt manifest under {}, so Ahjo cannot see when it changes",
            beads.display()
        ));
    }
    manifests.sort();
    let mut marker = Vec::new();
    for manifest in manifests {
        let bytes = std::fs::read(&manifest)
            .map_err(|error| format!("reading {}: {error}", manifest.display()))?;
        marker.extend_from_slice(manifest.as_os_str().as_encoded_bytes());
        marker.push(0);
        marker.extend_from_slice(&bytes);
        marker.push(0);
    }
    Ok(marker)
}
