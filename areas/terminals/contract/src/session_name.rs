//! A new session's name when none is given, the one rule the launcher, the
//! `ahjo session launch` command and agents share: the folder's own name,
//! numbered when taken (`ahjo`, `ahjo-2`). A folder inside a project starts
//! with the project's folder (`ahjo-engine`), so the panel groups it with
//! its project (AH63, ahjo-9exi). The harness is not in it; the sessions
//! list shows it beside the name.

use crate::session_copy::next_name;

/// The name for a session in `folder`, free among `taken`, made safe for
/// tmux (letters, digits, `_`, `-`). `projects` are the node's project
/// folders as far as the caller knows them, and `home` the folder `~`
/// stands for in them; a folder in none of them, or with none known, is
/// named after itself alone. Windows paths split at either slash, a drive
/// root is its letter and the home folder is `home`.
pub fn from_folder(folder: &str, projects: &[&str], home: Option<&str>, taken: &[&str]) -> String {
    let at = whole(folder, home);
    let roots: Vec<String> = projects.iter().map(|p| whole(p, home)).collect();
    // A project's own folder is named after itself, even inside another.
    let project = match roots.contains(&at) {
        true => None,
        false => roots
            .into_iter()
            .filter(|p| {
                at.strip_prefix(p.as_str())
                    .is_some_and(|r| r.starts_with('/'))
            })
            .max_by_key(String::len),
    };
    let own = last(folder);
    let mut base = String::new();
    let name = match project {
        Some(p) => format!("{}-{own}", last(&p)),
        None => own.to_string(),
    };
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            base.push(c);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    // 40 leaves room for a number within tmux's 50 that Ahjo allows.
    let base: String = base.trim_matches('-').chars().take(40).collect();
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() { "session" } else { base };
    if taken.contains(&base) {
        next_name(base, taken)
    } else {
        base.to_owned()
    }
}

/// `folder` written out from the root with `/` between its names and none
/// at its end, `~` read as `home`, so two writings of one folder compare.
fn whole(folder: &str, home: Option<&str>) -> String {
    let folder = folder.trim();
    let folder = match (folder.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            format!("{}{rest}", home.trim_end_matches(['/', '\\']))
        }
        _ => folder.to_owned(),
    };
    folder.replace('\\', "/").trim_end_matches('/').to_owned()
}

/// The folder's own name: its last part, a drive root's letter, `home`
/// for the home folder.
fn last(folder: &str) -> &str {
    let seps = ['/', '\\'];
    let last = folder
        .trim()
        .trim_end_matches(seps)
        .rsplit(seps)
        .next()
        .unwrap_or("")
        .trim_end_matches(':');
    if last == "~" { "home" } else { last }
}

#[cfg(test)]
mod tests {
    use super::from_folder;

    fn alone(folder: &str, taken: &[&str]) -> String {
        from_folder(folder, &[], None, taken)
    }

    #[test]
    fn a_session_is_named_after_its_folder_and_numbered_when_taken() {
        assert_eq!(alone("/srv/chrote", &[]), "chrote");
        assert_eq!(alone("/srv/ahjo/", &["ahjo"]), "ahjo-2");
        assert_eq!(alone("/srv/ahjo", &["ahjo", "ahjo-2"]), "ahjo-3");
        assert_eq!(alone("~", &[]), "home");
        assert_eq!(alone("~\\", &[]), "home");
        assert_eq!(alone(r"C:\Users\me\api\", &[]), "api");
        assert_eq!(alone(r"D:\", &[]), "D");
        assert_eq!(alone("/srv/my app/", &["my-app"]), "my-app-2");
        assert_eq!(alone("/", &[]), "session");
        assert_eq!(alone(&format!("/x/{}", "a".repeat(60)), &[]).len(), 40);
    }

    /// The user launched in a nested folder of a project and got a session
    /// named only `engine`, grouped with nothing.
    #[test]
    fn a_folder_inside_a_project_starts_with_the_projects_folder() {
        let projects = [
            "/srv",
            "/srv/ahjo",
            "/home/me/tavern",
            "/home/me/tavern/sanctum",
            r"C:\work\api",
        ];
        let name =
            |folder: &str, taken: &[&str]| from_folder(folder, &projects, Some("/home/me"), taken);
        assert_eq!(name("/srv/ahjo", &[]), "ahjo", "a project's own folder");
        assert_eq!(name("/srv/ahjo/", &[]), "ahjo");
        assert_eq!(name("/srv/ahjo/engine", &[]), "ahjo-engine");
        assert_eq!(name("/srv/ahjo/areas/terminals/", &[]), "ahjo-terminals");
        assert_eq!(name("/srv/ahjo/engine", &["ahjo-engine"]), "ahjo-engine-2");
        assert_eq!(name("/srv/ops", &[]), "srv-ops", "the deepest project");
        assert_eq!(name("/srv/ahjo-worktrees/x", &[]), "srv-x", "not ahjo's");
        assert_eq!(name("~/tavern/characters/iris/", &[]), "tavern-iris");
        assert_eq!(name("~/tavern/sanctum", &[]), "sanctum");
        assert_eq!(name("/home/me/tavern/sanctum/x", &[]), "sanctum-x");
        assert_eq!(name(r"C:\work\api\src", &[]), "api-src");
        assert_eq!(name("/opt/tool", &[]), "tool", "in no project");
        assert_eq!(name("~", &[]), "home");
        let long = format!("/srv/{}/x", "a".repeat(45));
        let projects = [long.trim_end_matches("/x")];
        let named = from_folder(&long, &projects, None, &[]);
        assert_eq!(named.len(), 40, "{named}");
        assert!(!named.ends_with('-'));
    }
}
