//! Which editor of a folder shows the sidebar. Many panes of a multiplexer can run `zein` in one
//! folder, but only one of them shows the files. The owner writes its id to a small file and
//! touches the file every second. The other editors read the file and close their sidebar.
//! A file that nobody touched for three seconds has no owner (for example after a crash).

use super::{App, Focus, session};
use std::{fs, path::{Path, PathBuf}, time::{Duration, Instant, SystemTime}};

/// How often the owner touches the file, and how often the others read it.
pub const BEAT: Duration = Duration::from_secs(1);
const STALE: Duration = Duration::from_secs(3);

pub fn new_id() -> String {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{nanos}", std::process::id())
}

pub fn path_for(root: &Path) -> Option<PathBuf> {
    Some(session::state_dir()?.join("sidebar").join(session::file_name(root)))
}

/// Take the sidebar from the other editors.
pub fn claim(path: &Path, id: &str) {
    let _ = session::write_private(path, id);
}

/// Keep the sidebar if this editor owns it, or if nobody does. Return false if another editor owns it.
pub fn hold(path: &Path, id: &str) -> bool {
    let owner = fs::read_to_string(path).ok();
    let fresh = fs::metadata(path).and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok()).is_some_and(|age| age < STALE);
    match owner {
        Some(o) if o == id => {
            let _ = fs::File::options().write(true).open(path).and_then(|f| f.set_modified(SystemTime::now()));
            true
        }
        Some(_) if fresh => false,
        _ => {
            claim(path, id);
            true
        }
    }
}

/// Give the sidebar back when the editor quits, if this editor owns it.
pub fn release(path: &Path, id: &str) {
    if fs::read_to_string(path).is_ok_and(|o| o == id) {
        let _ = fs::remove_file(path);
    }
}

impl App {
    /// At the start: show the sidebar only if no other editor of this folder shows it.
    pub(super) fn settle_sidebar(&mut self) {
        if let Some(path) = &self.side_file && self.sidebar && !hold(path, &self.side_id) {
            self.sidebar = false;
        }
        self.side_was_shown = self.sidebar;
        self.next_side = Instant::now() + BEAT;
    }

    /// If the user opened the sidebar here, take it. If another editor took it, close it here.
    pub(super) fn tick_sidebar(&mut self) {
        let Some(path) = &self.side_file else { return };
        if self.sidebar && !self.side_was_shown {
            claim(path, &self.side_id);
            self.next_side = Instant::now() + BEAT;
        }
        self.side_was_shown = self.sidebar;
        if self.sidebar && Instant::now() >= self.next_side {
            self.next_side = Instant::now() + BEAT;
            if !hold(path, &self.side_id) {
                self.sidebar = false;
                self.side_was_shown = false;
                if self.focus == Focus::Sidebar {
                    self.focus = Focus::Editor;
                }
            }
        }
    }

    /// Time until the next look at the file. Nothing runs while the sidebar is hidden.
    pub(super) fn side_delay(&self) -> Option<Duration> {
        (self.sidebar && self.side_file.is_some()).then(|| self.next_side.saturating_duration_since(Instant::now()))
    }

    pub(super) fn release_sidebar(&self) {
        if let Some(path) = &self.side_file {
            release(path, &self.side_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sidebar").join("x");
        (dir, path)
    }

    #[test]
    fn the_first_editor_gets_the_sidebar() {
        let (_dir, path) = file();
        assert!(hold(&path, "a"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert!(hold(&path, "a"));
    }

    #[test]
    fn a_second_editor_does_not_get_it_but_can_claim_it() {
        let (_dir, path) = file();
        assert!(hold(&path, "a"));
        assert!(!hold(&path, "b"));
        claim(&path, "b");
        assert!(hold(&path, "b"));
        assert!(!hold(&path, "a"));
    }

    #[test]
    fn only_the_owner_gives_the_sidebar_back() {
        let (_dir, path) = file();
        claim(&path, "a");
        release(&path, "b");
        assert!(path.exists());
        release(&path, "a");
        assert!(!path.exists());
    }

    #[test]
    fn a_file_that_nobody_touches_has_no_owner() {
        let (_dir, path) = file();
        claim(&path, "a");
        let old = SystemTime::now() - Duration::from_secs(10);
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert!(hold(&path, "b"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "b");
    }
}
