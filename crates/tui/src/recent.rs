//! The folders (projects) that the user opened lately, newest first. One absolute path on each line.
//!
//! The file is `projects` in the state folder, next to the sessions.

use super::session;
use std::path::PathBuf;

const MAX: usize = 20;

fn file() -> Option<PathBuf> {
    Some(session::state_dir()?.join("projects"))
}

pub(super) fn parse(text: &str) -> Vec<PathBuf> {
    text.lines().map(PathBuf::from).filter(|p| p.is_absolute()).take(MAX).collect()
}

pub(super) fn to_text(list: &[PathBuf]) -> String {
    list.iter().filter(|p| !p.to_string_lossy().contains('\n')).map(|p| format!("{}\n", p.display())).collect()
}

/// Put `path` at the front. A path is in the list one time only.
pub(super) fn push(list: &mut Vec<PathBuf>, path: PathBuf) {
    list.retain(|p| *p != path);
    list.insert(0, path);
    list.truncate(MAX);
}

pub(super) fn load() -> Vec<PathBuf> {
    file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(vec![], |t| parse(&t))
}

pub(super) fn save(list: &[PathBuf]) {
    let Some(file) = file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&file, to_text(list)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_in_the_list_one_time_and_the_newest_is_first() {
        let mut list = vec![];
        for p in ["/a", "/b", "/c", "/a"] {
            push(&mut list, PathBuf::from(p));
        }
        assert_eq!(list, [PathBuf::from("/a"), "/c".into(), "/b".into()]);
    }

    #[test]
    fn the_list_has_a_limit() {
        let mut list = vec![];
        for i in 0..30 {
            push(&mut list, PathBuf::from(format!("/f{i}")));
        }
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0], PathBuf::from("/f29"));
    }

    #[test]
    fn the_text_round_trips_and_skips_bad_lines() {
        let list = vec![PathBuf::from("/a b/c.txt"), PathBuf::from("/d")];
        assert_eq!(parse(&to_text(&list)), list);
        assert_eq!(parse("relative.txt\n\n/ok\n"), [PathBuf::from("/ok")]);
        assert_eq!(to_text(&[PathBuf::from("/bad\nname")]), "");
    }
}
