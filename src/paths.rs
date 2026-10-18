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
// longest common prefix of matching directories and lists them.
pub fn complete_dir(text: &str, home: &Path) -> (Option<String>, Vec<String>) {
    // Every separator is one byte, so the slices stay on char boundaries.
    let (parent, prefix) = match text.rfind(SEPARATORS) {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text),
    };
    let dir = expand_home(if parent.is_empty() { "." } else { parent }, home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (None, Vec::new());
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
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
        format!("{parent}{common}{}", SEPARATORS[0])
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

    #[test]
    fn tilde_paths() {
        let home = Path::new("/home/me");
        assert_eq!(tilde(Path::new("/home/me"), home), "~");
        assert_eq!(tilde(Path::new("/home/me/Coding"), home), "~/Coding");
        assert_eq!(tilde(Path::new("/tmp"), home), "/tmp");
    }
}
