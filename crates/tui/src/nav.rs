//! The places that you jumped from. "Go back" returns to them and "Go forward" undoes that.

use super::App;
use std::path::PathBuf;

const LIMIT: usize = 100;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Place {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

#[derive(Default)]
pub(super) struct Nav {
    back: Vec<Place>,
    forward: Vec<Place>,
}

impl Nav {
    /// Remember `here` before a jump. A new jump drops the places that "Go forward" had.
    /// Two jumps from the same line count once.
    pub fn record(&mut self, here: Place) {
        self.forward.clear();
        match self.back.last_mut() {
            Some(last) if last.path == here.path && last.line == here.line => *last = here,
            _ => self.back.push(here),
        }
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
    }

    /// The place to go back to. `here` is kept for "Go forward".
    pub fn back(&mut self, here: Place) -> Option<Place> {
        let place = self.back.pop()?;
        self.forward.push(here);
        Some(place)
    }

    pub fn forward(&mut self, here: Place) -> Option<Place> {
        let place = self.forward.pop()?;
        self.back.push(here);
        Some(place)
    }
}

impl App {
    fn here(&mut self) -> Option<Place> {
        let b = &self.docs[self.active].buf;
        let (line, col) = b.line_col();
        Some(Place { path: b.path.clone()?, line, col })
    }

    /// Call this before a jump to another place, so that "Go back" can return.
    pub(super) fn remember(&mut self) {
        if let Some(here) = self.here() {
            self.nav.record(here);
        }
    }

    pub(super) fn jump_to(&mut self, place: Place) {
        self.open_file(place.path);
        let b = &mut self.doc().buf;
        b.set_cursor_at(place.line, place.col, false);
        self.follow_cursor();
    }

    pub(super) fn go_back(&mut self) {
        let Some(here) = self.here() else { return };
        match self.nav.back(here) {
            Some(place) => self.jump_to(place),
            None => self.msg = "No earlier place.".into(),
        }
    }

    pub(super) fn go_forward(&mut self) {
        let Some(here) = self.here() else { return };
        match self.nav.forward(here) {
            Some(place) => self.jump_to(place),
            None => self.msg = "No later place.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(file: &str, line: usize) -> Place {
        Place { path: file.into(), line, col: 0 }
    }

    #[test]
    fn back_and_forward_walk_the_same_path() {
        let mut nav = Nav::default();
        nav.record(at("a", 1));
        nav.record(at("b", 5));
        // Now the user is in c:9.
        assert_eq!(nav.back(at("c", 9)), Some(at("b", 5)));
        assert_eq!(nav.back(at("b", 5)), Some(at("a", 1)));
        assert_eq!(nav.back(at("a", 1)), None);
        assert_eq!(nav.forward(at("a", 1)), Some(at("b", 5)));
        assert_eq!(nav.forward(at("b", 5)), Some(at("c", 9)));
        assert_eq!(nav.forward(at("c", 9)), None);
    }

    #[test]
    fn a_new_jump_clears_forward() {
        let mut nav = Nav::default();
        nav.record(at("a", 1));
        nav.back(at("b", 2));
        nav.record(at("a", 7));
        assert_eq!(nav.forward(at("x", 0)), None);
    }

    #[test]
    fn jumps_from_one_line_count_once_and_the_list_has_a_limit() {
        let mut nav = Nav::default();
        nav.record(Place { path: "a".into(), line: 3, col: 1 });
        nav.record(Place { path: "a".into(), line: 3, col: 8 });
        assert_eq!(nav.back(at("b", 0)), Some(Place { path: "a".into(), line: 3, col: 8 }));
        assert_eq!(nav.back(at("a", 3)), None);
        for i in 0..250 {
            nav.record(at("f", i));
        }
        let mut count = 0;
        while nav.back(at("z", 0)).is_some() {
            count += 1;
        }
        assert_eq!(count, LIMIT);
    }

    fn app(dir: &std::path::Path) -> App {
        for (name, text) in [("a.txt", "1\n2\n3\n4\n"), ("b.txt", "x\ny\n")] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        App::new(vec![dir.join("a.txt"), dir.join("b.txt")], super::super::config::Config::parse("").0)
    }

    #[test]
    fn go_back_returns_to_the_place_before_a_jump_and_go_forward_undoes_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.select_tab(0);
        app.doc().buf.set_cursor_at(1, 0, false);
        app.remember();
        app.doc().buf.set_cursor_at(3, 0, false);
        assert_eq!(app.doc().buf.line_col(), (3, 0));
        app.go_back();
        assert_eq!(app.doc().buf.line_col(), (1, 0));
        app.go_forward();
        assert_eq!(app.doc().buf.line_col(), (3, 0));
        app.go_forward();
        assert_eq!(app.msg, "No later place.");
    }

    #[test]
    fn go_back_switches_to_the_earlier_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.select_tab(0);
        app.doc().buf.set_cursor_at(2, 0, false);
        app.remember();
        app.select_tab(1);
        app.go_back();
        assert_eq!(app.active, 0);
        assert_eq!(app.doc().buf.line_col(), (2, 0));
        app.go_forward();
        assert_eq!(app.active, 1);
    }
}
