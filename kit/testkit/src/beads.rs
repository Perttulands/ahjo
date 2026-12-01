//! A stand-in `bd`, the Beads command line, for a test whose projects hold
//! stores: it reads nothing but the files the test writes.

use std::path::{Path, PathBuf};

/// Answers `bd ... config list` in a folder holding `.beads` with that
/// store's `.beads/config.json` (`{}` without one), and counts each read in
/// `.beads/reads`; with `.beads/broken` it fails as a locked store does.
/// Anything else it was asked fails.
const FAKE_BD: &str = r#"#!/bin/sh
case "$*" in
  *"config list"*) ;;
  *) echo "Error: unexpected bd $*" >&2; exit 2 ;;
esac
[ -d .beads ] || { echo "Error: no beads database found" >&2; exit 1; }
echo read >> .beads/reads
[ -f .beads/broken ] && { echo "Error: database is locked" >&2; exit 1; }
if [ -f .beads/config.json ]; then cat .beads/config.json; else echo '{}'; fi
"#;

/// Writes the stand-in into `dir` and answers its path.
pub fn fake_bd(dir: &Path) -> PathBuf {
    let path = dir.join("bd");
    crate::tmux::write_script(&path, FAKE_BD);
    path
}
