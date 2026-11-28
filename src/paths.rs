use std::path::{Path, PathBuf};

use crate::platform::SEPARATORS;

// `~/Coding/api`, or `~\Coding\api` on Windows.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{}{}", SEPARATORS[0], rest.display()),
        Err(_) => path.display().to_string(),
    }
}

// On Windows both `~/x` and `~\x` are the home folder's x.
pub fn expand_home(text: &str, home: &Path) -> PathBuf {
    match text.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with(SEPARATORS) => {
            home.join(rest.trim_start_matches(SEPARATORS))
        }
        _ => PathBuf::from(text),
    }
}

pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

// Shell-style Tab completion for the new-tab folder input: completes to the
// longest common prefix of matching directories and lists them. A folder it
// completes whole ends with the separator typed last, so `~/Co` on Windows
// becomes `~/Coding/`, not `~/Coding\`.
pub fn complete_dir(text: &str, home: &Path) -> (Option<String>, Vec<String>) {
    // Every separator is one byte, so the slices stay on char boundaries.
    let (parent, prefix) = match text.rfind(SEPARATORS) {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text),
    };
    let separator = parent.chars().last().unwrap_or(SEPARATORS[0]);
    let dir = expand_home(if parent.is_empty() { "." } else { parent }, home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (None, Vec::new());
    };
    // By name first, then by the kind the folder listing already gives, so
    // a big folder costs a stat only for a link whose name matches.
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e)))
        .filter(|(n, _)| n.starts_with(prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
        .filter(|(_, e)| {
            e.file_type()
                .is_ok_and(|kind| kind.is_dir() || (kind.is_symlink() && e.path().is_dir()))
        })
        .map(|(n, _)| n)
        .collect();
    names.sort();
    let Some(first) = names.first() else {
        return (None, names);
    };
    let common = names.iter().fold(first.clone(), |acc, n| {
        acc.chars()
            .zip(n.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect()
    });
    let completed = if names.len() == 1 {
        format!("{parent}{common}{separator}")
    } else {
        format!("{parent}{common}")
    };
    let changed = (completed != text).then_some(completed);
    if names.len() == 1 {
        names.clear();
    }
    (changed, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_expansion() {
        let home = Path::new("/home/me");
        assert_eq!(expand_home("~", home), PathBuf::from("/home/me"));
        assert_eq!(expand_home("~/", home), PathBuf::from("/home/me/"));
        assert_eq!(expand_home("~/a/b", home), PathBuf::from("/home/me/a/b"));
        assert_eq!(expand_home("~bob/x", home), PathBuf::from("~bob/x"));
        assert_eq!(expand_home("/tmp", home), PathBuf::from("/tmp"));
    }

    #[test]
    fn directory_completion() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["Coding", "Code", "Docs", ".config"] {
            std::fs::create_dir(tmp.path().join(d)).unwrap();
        }
        std::fs::write(tmp.path().join("Cfile"), "").unwrap();
        let home = tmp.path();
        assert_eq!(
            complete_dir("~/Co", home),
            (Some("~/Cod".into()), vec!["Code".into(), "Coding".into()])
        );
        assert_eq!(
            complete_dir("~/Codi", home),
            (Some("~/Coding/".into()), vec![])
        );
        assert_eq!(complete_dir("~/D", home).0.as_deref(), Some("~/Docs/"));
        assert_eq!(complete_dir("~/.c", home).0.as_deref(), Some("~/.config/"));
        assert_eq!(complete_dir("~/", home).1, vec!["Code", "Coding", "Docs"]);
        assert_eq!(complete_dir("~/zz", home), (None, vec![]));
    }

    // A link to a folder completes like the folder.
    #[test]
    fn a_link_to_a_folder_completes() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("real")).unwrap();
        // Windows makes links only in developer mode.
        if crate::platform::symlink_dir(&tmp.path().join("real"), &tmp.path().join("linked"))
            .is_err()
        {
            return;
        }
        let home = tmp.path();
        assert_eq!(
            complete_dir("~/li", home),
            (Some("~/linked/".into()), vec![])
        );
        assert_eq!(complete_dir("~/", home).1, vec!["linked", "real"]);
    }

    #[test]
    fn tilde_paths() {
        let home = Path::new("/home/me");
        assert_eq!(tilde(Path::new("/home/me"), home), "~");
        let coding = format!("~{}Coding", SEPARATORS[0]);
        assert_eq!(tilde(Path::new("/home/me/Coding"), home), coding);
        assert_eq!(tilde(Path::new("/tmp"), home), "/tmp");
    }
}
