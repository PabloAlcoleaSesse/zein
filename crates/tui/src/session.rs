//! The open files of a project, saved when the editor quits and restored at the next start.
//!
//! One file per folder: `$XDG_STATE_HOME/zein/sessions/<folder>-<hash>`, or under `~/.local/state`.
//! The first line is `active N`. Each other line is `line TAB column TAB scroll TAB path`.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

pub struct Entry {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub sy: usize,
}

pub struct Session {
    pub files: Vec<Entry>,
    pub active: usize,
}

impl Session {
    pub fn to_text(&self) -> String {
        let mut out = format!("active {}\n", self.active);
        for e in self.files.iter().filter(|e| !e.path.to_string_lossy().contains('\n')) {
            out.push_str(&format!("{}\t{}\t{}\t{}\n", e.line, e.col, e.sy, e.path.display()));
        }
        out
    }

    pub fn parse(text: &str) -> Session {
        let mut s = Session { files: vec![], active: 0 };
        for line in text.lines() {
            if let Some(n) = line.strip_prefix("active ") {
                s.active = n.trim().parse().unwrap_or(0);
                continue;
            }
            let mut f = line.splitn(4, '\t');
            let (Some(l), Some(c), Some(y), Some(p)) = (f.next(), f.next(), f.next(), f.next()) else { continue };
            if let (Ok(line), Ok(col), Ok(sy)) = (l.parse(), c.parse(), y.parse()) {
                s.files.push(Entry { path: PathBuf::from(p), line, col, sy });
            }
        }
        if s.active >= s.files.len() {
            s.active = 0;
        }
        s
    }

    pub fn load(cwd: &Path) -> Option<Session> {
        let text = std::fs::read_to_string(path_for(cwd)?).ok()?;
        Some(Self::parse(&text)).filter(|s| !s.files.is_empty())
    }

    pub fn save(&self, cwd: &Path) {
        let Some(path) = path_for(cwd) else { return };
        if self.files.is_empty() {
            let _ = std::fs::remove_file(path);
        } else if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, self.to_text()));
        }
    }
}

/// The folder for the state files of the editor.
pub fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("state")))?;
    Some(base.join("zein"))
}

pub(super) fn file_name(cwd: &Path) -> String {
    let mut h = DefaultHasher::new();
    cwd.hash(&mut h);
    let name = cwd.file_name().map_or("root".into(), |n| n.to_string_lossy().into_owned());
    format!("{name}-{:016x}", h.finish())
}

fn path_for(cwd: &Path) -> Option<PathBuf> {
    Some(state_dir()?.join("sessions").join(file_name(cwd)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn entry(p: &str, line: usize, col: usize, sy: usize) -> Entry {
        Entry { path: PathBuf::from(p), line, col, sy }
    }

    #[test]
    fn text_round_trip() {
        let s = Session { files: vec![entry("a.rs", 3, 4, 1), entry("dir/with space.txt", 0, 0, 0)], active: 1 };
        let back = Session::parse(&s.to_text());
        assert_eq!(back.active, 1);
        assert_eq!(back.files.len(), 2);
        assert_eq!((back.files[0].path.as_path(), back.files[0].line, back.files[0].col, back.files[0].sy), (Path::new("a.rs"), 3, 4, 1));
        assert_eq!(back.files[1].path, Path::new("dir/with space.txt"));
    }

    #[test]
    fn a_path_may_hold_a_tab() {
        let s = Session { files: vec![entry("a\tb.txt", 1, 2, 3)], active: 0 };
        assert_eq!(Session::parse(&s.to_text()).files[0].path, Path::new("a\tb.txt"));
    }

    #[test]
    fn bad_lines_are_skipped_and_active_is_clamped() {
        let s = Session::parse("active 9\nnonsense\n1\t2\tx\tbad.txt\n5\t6\t7\tgood.txt\n\n");
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.files[0].path, Path::new("good.txt"));
        assert_eq!(s.active, 0);
        assert!(Session::parse("").files.is_empty());
    }

    #[test]
    fn each_folder_has_its_own_session_file() {
        let a = file_name(Path::new("/work/one"));
        assert_eq!(a, file_name(Path::new("/work/one")));
        assert_ne!(a, file_name(Path::new("/work/two")));
        assert!(a.starts_with("one-"), "{a}");
    }
}
