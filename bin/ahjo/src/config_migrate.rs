//! Bring an older config up to this node's words when the updated node
//! starts successfully: retired sections take their new names, and GitHub
//! repositories leave `[issue] projects` for `[issue] repositories`.

use std::io::Write;
use std::path::{Path, PathBuf};

use ahjo_core::Error;
use ahjo_node_kit::Config;
use toml_edit::DocumentMut;

const RENAMES: &[(&str, &str)] = &[
    ("agents", "harness"),
    ("work", "issue"),
    ("missions", "relays"),
];

pub struct ConfigRename {
    path: PathBuf,
    original: String,
    updated: String,
}

impl ConfigRename {
    pub fn load(path: &Path) -> Result<(Config, Option<Self>), Error> {
        let bad =
            |message: &str| Error::new("bad_config", format!("{}: {message}", path.display()));
        let original = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Config::parse_file("", path.to_owned())?, None));
            }
            Err(error) => return Err(bad(&error.to_string())),
        };
        let mut doc = original
            .parse::<DocumentMut>()
            .map_err(|error| bad(&error.to_string()))?;
        let mut changed = false;
        for (old, new) in RENAMES {
            let Some(section) = doc.remove(old) else {
                continue;
            };
            if doc.contains_key(new) {
                return Err(bad(&format!(
                    "both [{old}] and [{new}] are set. Move the settings into [{new}]."
                )));
            }
            doc.insert(new, section);
            changed = true;
        }
        changed |= move_repositories(&mut doc);
        if !changed {
            return Ok((Config::parse_file(&original, path.to_owned())?, None));
        }
        let updated = doc.to_string();
        let config = Config::parse_file(&updated, path.to_owned())?;
        Ok((
            config,
            Some(Self {
                path: path.to_owned(),
                original,
                updated,
            }),
        ))
    }

    /// Only record the rename after the config has built the node.
    pub fn save(self) -> Result<(), Error> {
        let bad =
            |message: &str| Error::new("bad_config", format!("{}: {message}", self.path.display()));
        let current =
            std::fs::read_to_string(&self.path).map_err(|error| bad(&error.to_string()))?;
        if current != self.original {
            return Err(bad(
                "the config changed while the node started. Start it again.",
            ));
        }
        let replace = || -> std::io::Result<()> {
            let target = self.path.canonicalize()?;
            let mode = std::fs::metadata(&target)?.permissions();
            let mut staged =
                tempfile::NamedTempFile::new_in(target.parent().unwrap_or_else(|| Path::new(".")))?;
            staged.as_file().set_permissions(mode)?;
            staged.write_all(self.updated.as_bytes())?;
            staged.as_file().sync_all()?;
            staged.persist(target)?;
            Ok(())
        };
        replace().map_err(|error| bad(&error.to_string()))
    }
}

/// Moves `github` lines from `[issue] projects` to the end of `[issue]
/// repositories`: a repository is not a project. Whether any moved.
fn move_repositories(doc: &mut DocumentMut) -> bool {
    let Some(issue) = doc.get_mut("issue").and_then(|i| i.as_table_like_mut()) else {
        return false;
    };
    let Some(projects) = issue.get_mut("projects").and_then(|p| p.as_array_mut()) else {
        return false;
    };
    let is_repository = |v: &toml_edit::Value| {
        v.as_str()
            .is_some_and(|line| line.trim_start().starts_with("github "))
    };
    let moved: Vec<toml_edit::Value> = projects
        .iter()
        .filter(|v| is_repository(v))
        .cloned()
        .collect();
    if moved.is_empty() {
        return false;
    }
    projects.retain(|v| !is_repository(v));
    let repositories = issue
        .entry("repositories")
        .or_insert(toml_edit::value(toml_edit::Array::new()));
    match repositories.as_array_mut() {
        Some(list) => {
            for line in moved {
                list.push_formatted(line);
            }
        }
        // Not a list: the node refuses it, naming it, and nothing moves.
        None => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_rename_preserves_settings_and_the_config_path() {
        let dir = ahjo_testkit::fresh_dir("renamed-config");
        let path = dir.join("custom.toml");
        let before = "# Keep this comment\n[agents]\npath = [\"./tools\"]\n# Leave it off\nenabled = false\n\n[work]\nprojects = [\"beads ./project\"]\n\n[missions]\nnotify_command = \"notify\"\n";
        std::fs::write(&path, before).unwrap();

        let (config, rename) = ConfigRename::load(&path).unwrap();
        assert_eq!(config.file(), path);
        assert!(!config.enabled("harness").unwrap());
        let shown = config.show(Some("harness"), &["harness"]).unwrap();
        assert_eq!(shown.sections["harness"]["path"][0], "./tools");
        let shown = config.show(Some("issue"), &["issue"]).unwrap();
        assert_eq!(shown.sections["issue"]["projects"][0], "beads ./project");
        let shown = config.show(Some("relays"), &["relays"]).unwrap();
        assert_eq!(shown.sections["relays"]["notify_command"], "notify");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        rename.unwrap().save().unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(
            after.contains("[harness]") && after.contains("[issue]") && after.contains("[relays]")
        );
        assert!(after.contains("# Keep this comment") && after.contains("# Leave it off"));
        assert!(ConfigRename::load(&path).unwrap().1.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn repositories_leave_the_projects_for_their_own_key() {
        let dir = ahjo_testkit::fresh_dir("repositories-config");
        let path = dir.join("config.toml");
        let before = "[issue]\n# The stores\nprojects = [\"beads /srv/a\", \"github o/r ~/r\", \"beads /srv/b\"]\n";
        std::fs::write(&path, before).unwrap();
        let (config, rename) = ConfigRename::load(&path).unwrap();
        let shown = config.show(Some("issue"), &["issue"]).unwrap();
        assert_eq!(
            shown.sections["issue"]["projects"],
            serde_json::json!(["beads /srv/a", "beads /srv/b"])
        );
        assert_eq!(
            shown.sections["issue"]["repositories"],
            serde_json::json!(["github o/r ~/r"])
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        rename.unwrap().save().unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("# The stores"), "{after}");
        assert!(ConfigRename::load(&path).unwrap().1.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
