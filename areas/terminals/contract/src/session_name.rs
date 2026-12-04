//! A new session's name when none is given, the one rule the launcher, the
//! `ahjo session launch` command and agents share: the folder's own name,
//! numbered when taken (`ahjo`, `ahjo-2`). The harness is not in it; the
//! sessions list shows it beside the name (AH63).

use crate::session_copy::next_name;

/// The folder's last part made safe for tmux (letters, digits, `_`, `-`),
/// free among `taken`. Windows paths split at either slash, a drive root is
/// its letter and the home folder is `home`.
pub fn from_folder(folder: &str, taken: &[&str]) -> String {
    let seps = ['/', '\\'];
    let last = folder
        .trim()
        .trim_end_matches(seps)
        .rsplit(seps)
        .next()
        .unwrap_or("")
        .trim_end_matches(':');
    let last = if last == "~" { "home" } else { last };
    let mut base = String::new();
    for c in last.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            base.push(c);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    // 40 leaves room for a number within tmux's 50 that Ahjo allows.
    let base: String = base.trim_matches('-').chars().take(40).collect();
    let base = if base.is_empty() {
        "session".to_owned()
    } else {
        base
    };
    if taken.contains(&base.as_str()) {
        next_name(&base, taken)
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::from_folder;

    #[test]
    fn a_session_is_named_after_its_folder_and_numbered_when_taken() {
        assert_eq!(from_folder("/srv/chrote", &[]), "chrote");
        assert_eq!(from_folder("/srv/ahjo/", &["ahjo"]), "ahjo-2");
        assert_eq!(from_folder("/srv/ahjo", &["ahjo", "ahjo-2"]), "ahjo-3");
        assert_eq!(from_folder("~", &[]), "home");
        assert_eq!(from_folder("~\\", &[]), "home");
        assert_eq!(from_folder(r"C:\Users\me\api\", &[]), "api");
        assert_eq!(from_folder(r"D:\", &[]), "D");
        assert_eq!(from_folder("/srv/my app/", &["my-app"]), "my-app-2");
        assert_eq!(from_folder("/", &[]), "session");
        assert_eq!(
            from_folder(&format!("/x/{}", "a".repeat(60)), &[]).len(),
            40
        );
    }
}
