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
        } else {
            let _ = write_private(&path, &self.to_text());
        }
    }
}

/// Take the right to save the session of a folder. Only one running editor holds it, so that
/// two panes of a multiplexer in the same folder do not overwrite the session of each other.
/// The editor keeps the file open. The lock ends when the file closes.
pub fn lock(cwd: &Path) -> Option<std::fs::File> {
    let mut name = path_for(cwd)?.into_os_string();
    name.push(".lock");
    lock_at(Path::new(&name))
}

fn lock_at(path: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(path).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// Write a state file. Only the user can read it, and a crash during the write leaves the old file.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    zein_core::storage::write_atomic(path, |file| file.write_all(text.as_bytes()))
}

/// The folder for the state files of the editor.
pub fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("state")))?;
    Some(base.join("zein"))
}

/// The name of the state files of a folder: its name and a hash of its path. The hash is FNV-1a, so
/// it is the same in every version of Rust. (`DefaultHasher` may change between versions.)
pub(super) fn file_name(cwd: &Path) -> String {
    let hash = cwd.as_os_str().as_encoded_bytes().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    format!("{}-{hash:016x}", folder_name(cwd))
}

fn folder_name(cwd: &Path) -> String {
    cwd.file_name().map_or("root".into(), |n| n.to_string_lossy().into_owned())
}

/// The name that older versions of the editor gave. Only `migrate` uses it.
fn legacy_file_name(cwd: &Path) -> String {
    let mut h = DefaultHasher::new();
    cwd.hash(&mut h);
    format!("{}-{:016x}", folder_name(cwd), h.finish())
}

/// Give the state files of an older version the new name, so that no session or recovery copy is lost.
pub fn migrate(cwd: &Path) {
    if let Some(dir) = state_dir() {
        migrate_in(&dir, cwd);
    }
}

fn migrate_in(state: &Path, cwd: &Path) {
    let (old, new) = (legacy_file_name(cwd), file_name(cwd));
    for (kind, suffix) in [("sessions", ""), ("sessions", ".lock"), ("recovery", "")] {
        let dir = state.join(kind);
        let (from, to) = (dir.join(format!("{old}{suffix}")), dir.join(format!("{new}{suffix}")));
        if from.exists() && !to.exists() {
            let _ = std::fs::rename(from, to);
        }
    }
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
    #[cfg(unix)]
    fn state_files_are_private_and_replaced_whole() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep").join("file");
        write_private(&path, "one\n").unwrap();
        write_private(&path, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0, "other users must not read it");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no temporary file stays");
    }

    #[test]
    fn only_one_editor_owns_the_session_of_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("sessions").join("x.lock");
        let first = lock_at(&lock);
        assert!(first.is_some());
        assert!(lock_at(&lock).is_none());
        drop(first);
        // Another test can start a program at this moment. The program holds a copy of the file
        // until it runs `exec`, so wait a little.
        let free = (0..100).any(|_| lock_at(&lock).is_some() || { std::thread::sleep(std::time::Duration::from_millis(10)); false });
        assert!(free);
    }

    #[test]
    fn the_name_of_a_state_file_never_changes() {
        // FNV-1a of the path. If this test fails, every saved session and recovery copy loses its name.
        assert_eq!(file_name(Path::new("/work/one")), "one-f8e06a2949fa2698");
        assert_eq!(file_name(Path::new("/")), "root-af63a24c860189fe");
    }

    #[test]
    fn old_state_files_get_the_new_name() {
        let state = tempfile::tempdir().unwrap();
        let cwd = Path::new("/work/one");
        let old = legacy_file_name(cwd);
        assert_ne!(old, file_name(cwd));
        for (kind, is_dir) in [("sessions", false), ("recovery", true)] {
            let dir = state.path().join(kind);
            std::fs::create_dir_all(&dir).unwrap();
            if is_dir {
                std::fs::create_dir(dir.join(&old)).unwrap();
                std::fs::write(dir.join(&old).join("keep"), "x").unwrap();
            } else {
                std::fs::write(dir.join(&old), "active 0\n").unwrap();
                std::fs::write(dir.join(format!("{old}.lock")), "").unwrap();
            }
        }
        migrate_in(state.path(), cwd);
        let new = file_name(cwd);
        assert!(state.path().join("sessions").join(&new).is_file());
        assert!(state.path().join("sessions").join(format!("{new}.lock")).is_file());
        assert!(state.path().join("recovery").join(&new).join("keep").is_file());
        assert!(!state.path().join("sessions").join(&old).exists());
        // A second run, or a folder that has both names, changes nothing.
        std::fs::write(state.path().join("sessions").join(&old), "other").unwrap();
        migrate_in(state.path(), cwd);
        assert_eq!(std::fs::read_to_string(state.path().join("sessions").join(&new)).unwrap(), "active 0\n");
    }

    #[test]
    fn each_folder_has_its_own_session_file() {
        let a = file_name(Path::new("/work/one"));
        assert_eq!(a, file_name(Path::new("/work/one")));
        assert_ne!(a, file_name(Path::new("/work/two")));
        assert!(a.starts_with("one-"), "{a}");
    }
}
