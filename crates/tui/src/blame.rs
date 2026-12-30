//! Git blame for the line of the cursor. The status bar shows who changed it, when and why.

use super::{App, git};
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_millis(250);

/// What we ask about: a document at a version, and a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Key {
    doc: u64,
    version: u64,
    line: usize,
}

#[derive(Default)]
pub(super) struct BlameState {
    wanted: Option<Key>,
    since: Option<Instant>,
    sent: Option<Key>,
    shown: Option<(Key, git::Blame)>,
    /// The user ran the command: show the answer as a message.
    command: bool,
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl App {
    /// The command "Git: blame, show who changed this line". It works even when the setting is off.
    pub(super) fn blame_command(&mut self) {
        if self.docs[self.active].buf.path.is_none() {
            self.msg = "Save the file first.".into();
            return;
        }
        self.blame.command = true;
        self.blame.sent = None;
        self.tick_blame();
    }

    pub(super) fn tick_blame(&mut self) {
        if !self.cfg.show_blame && !self.blame.command {
            return;
        }
        let d = &self.docs[self.active];
        let Some(path) = d.buf.path.clone() else { return };
        let key = Key { doc: d.id, version: d.buf.version(), line: d.buf.line_col().0 };
        if self.blame.wanted != Some(key) {
            self.blame.wanted = Some(key);
            self.blame.since = Some(Instant::now());
        }
        let waited = self.blame.command || self.blame.since.is_some_and(|t| t.elapsed() >= DELAY);
        if self.blame.sent == Some(key) || !waited {
            return;
        }
        self.blame.sent = Some(key);
        let text = d.buf.is_dirty().then(|| d.buf.text());
        self.git_pending += 1;
        self.git.request(git::Request::Blame { doc: key.doc, version: key.version, line: key.line, path, text });
    }

    pub(super) fn on_blame(&mut self, doc: u64, version: u64, line: usize, blame: Option<git::Blame>) {
        let key = Key { doc, version, line };
        if self.blame.command && self.blame.wanted == Some(key) {
            self.blame.command = false;
            self.msg = blame.as_ref().map_or("No Git history for this line.".to_string(), |b| git::blame_text(b, now()));
        }
        match blame {
            Some(b) => self.blame.shown = Some((key, b)),
            None if self.blame.shown.as_ref().is_some_and(|(k, _)| k.doc == doc) => self.blame.shown = None,
            None => {}
        }
    }

    /// The text for the status bar, if it is about the line of the cursor.
    pub(super) fn blame_note(&self) -> Option<String> {
        if !self.cfg.show_blame {
            return None;
        }
        let d = &self.docs[self.active];
        let (key, b) = self.blame.shown.as_ref()?;
        (key.doc == d.id && key.line == d.buf.line_col().0 && key.version == d.buf.version()).then(|| git::blame_text(b, now()))
    }

    /// The time until the next request is due.
    pub(super) fn blame_delay(&self) -> Option<Duration> {
        if !self.cfg.show_blame || self.blame.wanted == self.blame.sent {
            return None;
        }
        self.blame.since.map(|t| DELAY.saturating_sub(t.elapsed()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app(cfg: &str) -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        (App::new(vec![file], Config::parse(cfg).0), dir)
    }

    fn who() -> git::Blame {
        git::Blame { hash: "a".repeat(40), author: "Tess".into(), time: now() - 2 * 3_600, summary: "Add two".into() }
    }

    #[test]
    fn the_note_shows_only_for_the_line_that_was_asked() {
        let (mut app, _dir) = app("show_blame = true");
        let d = &app.docs[app.active];
        let (doc, version) = (d.id, d.buf.version());
        app.blame.shown = Some((Key { doc, version, line: 0 }, who()));
        assert_eq!(app.blame_note().as_deref(), Some("Tess, 2 hours ago · Add two"));
        app.docs[app.active].buf.set_cursor_at(1, 0, false);
        assert_eq!(app.blame_note(), None, "the cursor moved to another line");
        app.docs[app.active].buf.set_cursor_at(0, 0, false);
        app.docs[app.active].buf.insert_str("x");
        assert_eq!(app.blame_note(), None, "the text changed");
    }

    #[test]
    fn the_note_is_off_when_the_setting_is_off() {
        let (mut app, _dir) = app("");
        let d = &app.docs[app.active];
        app.blame.shown = Some((Key { doc: d.id, version: d.buf.version(), line: 0 }, who()));
        assert_eq!(app.blame_note(), None);
    }

    #[test]
    fn the_command_shows_the_answer_as_a_message() {
        let (mut app, _dir) = app("");
        app.blame_command();
        assert!(app.blame.command);
        let key = app.blame.wanted.unwrap();
        assert_eq!(app.blame.sent, Some(key), "the command asks at once");
        app.on_blame(key.doc, key.version, key.line, Some(who()));
        assert_eq!(app.msg, "Tess, 2 hours ago · Add two");
        assert!(!app.blame.command);
    }

    #[test]
    fn a_line_without_history_says_so() {
        let (mut app, _dir) = app("");
        app.blame_command();
        let key = app.blame.wanted.unwrap();
        app.on_blame(key.doc, key.version, key.line, None);
        assert_eq!(app.msg, "No Git history for this line.");
    }

    #[test]
    fn the_setting_asks_after_a_short_wait_and_only_once_for_a_line() {
        let (mut app, _dir) = app("show_blame = true");
        app.tick_blame();
        assert_eq!(app.blame.sent, None, "it waits for the cursor to rest");
        app.blame.since = Some(Instant::now() - DELAY);
        app.tick_blame();
        let first = app.blame.sent;
        assert!(first.is_some());
        let pending = app.git_pending;
        app.tick_blame();
        assert_eq!(app.git_pending, pending, "no second request for the same line");
        assert_eq!(app.blame_delay(), None);
    }

    #[test]
    fn an_unsaved_file_has_no_blame() {
        let mut app = App::new(vec![], Config::parse("show_blame = true").0);
        app.tick_blame();
        assert!(app.blame.sent.is_none());
        app.blame_command();
        assert_eq!(app.msg, "Save the file first.");
    }
}
