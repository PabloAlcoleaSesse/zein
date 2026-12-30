//! Language server commands that change text or list places: format, rename, references, fixes and symbols.

use super::{
    App, Focus, lsp, lsp_path,
    nav::Place,
    overlay::{Overlay, Picker},
};
use std::time::{Duration, Instant};
use zein_core::Buffer;
use zein_lsp::{Caps, Client, CodeAction, Event, FileEdit, Location, Symbol, TextEdit};

/// The kind of the request that waits for an answer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    Format,
    /// Format, then save the file.
    FormatSave,
    References,
    Rename,
    Actions,
    Symbols,
}

pub(super) struct Pending {
    id: u64,
    ask: Ask,
    doc: u64,
    version: u64,
    started: Instant,
}

/// What a row of a result list does.
pub(super) enum Entry {
    Go(Place),
    Fix(Vec<FileEdit>),
}

pub(super) struct ListUi {
    pub picker: Picker,
    pub entries: Vec<Entry>,
}

const WAIT: Duration = Duration::from_secs(10);
/// Format before a save waits less: the user waits for the save.
const WAIT_SAVE: Duration = Duration::from_secs(3);

/// Char ranges for the edits of a server. Columns count UTF-16 units. A line after the last one means the end.
pub(super) fn char_ranges(b: &Buffer, edits: &[TextEdit]) -> Vec<(usize, usize, String)> {
    let at = |(line, col): (usize, usize)| {
        if line >= b.line_count() {
            b.len_chars()
        } else {
            b.line_start(line) + zein_lsp::char_col(&b.line_text(line), col)
        }
    };
    edits.iter().map(|e| (at(e.start), at(e.end), e.text.clone())).collect()
}

fn short(path: &std::path::Path, root: &std::path::Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string()
}

impl App {
    /// Send a request to the server of the active file. `send` returns the id of the request.
    fn ask_server(&mut self, ask: Ask, what: &str, can: fn(Caps) -> bool, send: impl FnOnce(&mut Client, &std::path::Path, usize, usize) -> u64) -> bool {
        self.sync_doc(self.active, true);
        let d = &self.docs[self.active];
        let (Some(spec), Some(path)) = (d.path().and_then(|p| lsp::spec_for(p, &self.cfg.lsp)), lsp_path(d)) else {
            self.msg = "No language server for this file.".into();
            return false;
        };
        let (line, col) = d.buf.line_col();
        let col = zein_lsp::utf16_col(&d.buf.line_text(line), col);
        let (doc, version) = (d.id, d.buf.version());
        match self.servers.get_mut(&spec.key) {
            Some(lsp::State::Running(c)) if c.is_ready() => {
                if !can(c.caps()) {
                    self.msg = format!("The server of this file cannot {what}.");
                    return false;
                }
                let id = send(c, &path, line, col);
                self.pending = Some(Pending { id, ask, doc, version, started: Instant::now() });
                true
            }
            Some(s) => {
                self.msg = s.label();
                false
            }
            None => {
                self.msg = "No language server for this file.".into();
                false
            }
        }
    }

    pub(super) fn format_file(&mut self) {
        self.format(Ask::Format);
    }

    fn format(&mut self, ask: Ask) -> bool {
        let lang = self.docs[self.active].lang_name();
        let (tab, tabs) = (self.cfg.tab_size_for(lang), self.cfg.use_tabs_for(lang));
        self.ask_server(ask, "format files", |c| c.format, |c, p, _, _| c.format(p, tab, tabs))
    }

    /// Save the file. With `format_on_save`, format it first.
    pub(super) fn save_active(&mut self) {
        if self.cfg.format_on_save && self.docs[self.active].buf.path.is_some() {
            let msg = std::mem::take(&mut self.msg);
            if self.format(Ask::FormatSave) {
                self.msg = "Formatting…".into();
                return;
            }
            // No server, or it cannot format: save as it is.
            self.msg = msg;
        }
        self.request_save();
    }

    pub(super) fn find_references(&mut self) {
        self.ask_server(Ask::References, "find references", |c| c.references, |c, p, l, col| c.references(p, l, col));
    }

    pub(super) fn show_symbols(&mut self) {
        self.ask_server(Ask::Symbols, "list symbols", |c| c.symbols, |c, p, _, _| c.symbols(p));
    }

    pub(super) fn show_actions(&mut self) {
        let b = &self.docs[self.active].buf;
        let (cursor, sel) = (b.line_col(), b.selection());
        let to_pos = |p: usize| {
            let line = b.line_of(p);
            (line, zein_lsp::utf16_col(&b.line_text(line), p - b.line_start(line)))
        };
        let (start, end) = match sel {
            Some((s, e)) => (to_pos(s), to_pos(e)),
            None => {
                let p = (cursor.0, zein_lsp::utf16_col(&b.line_text(cursor.0), cursor.1));
                (p, p)
            }
        };
        let problems: Vec<_> = self.docs[self.active].diags.iter().filter(|g| (g.line, g.col) <= end && (g.end_line, g.end_col) >= start).cloned().collect();
        self.ask_server(Ask::Actions, "offer fixes", |c| c.actions, move |c, p, _, _| c.code_actions(p, start, end, &problems));
    }

    /// Ask for the new name. The word under the cursor is the start.
    pub(super) fn start_rename(&mut self) {
        let b = &self.docs[self.active].buf;
        let word = b.word_at(b.cursor()).or_else(|| b.cursor().checked_sub(1).and_then(|p| b.word_at(p)));
        match word {
            Some((s, e)) => self.overlay = Some(Overlay::Rename(b.slice_text(s, e))),
            None => self.msg = "Put the cursor on a name first.".into(),
        }
    }

    pub(super) fn rename_to(&mut self, name: String) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.ask_server(Ask::Rename, "rename", |c| c.rename, move |c, p, l, col| c.rename(p, l, col, &name));
    }

    /// Does this event answer the request that waits? Then handle it.
    pub(super) fn lsp_answer(&mut self, e: Event) {
        let id = match &e {
            Event::Format { id, .. } | Event::References { id, .. } | Event::Rename { id, .. } | Event::Actions { id, .. } | Event::Symbols { id, .. } | Event::Failed { id, .. } => *id,
            _ => return,
        };
        let Some(p) = self.pending.take_if(|p| p.id == id) else { return };
        let save_after = p.ask == Ask::FormatSave;
        match e {
            Event::Format { edits, .. } => {
                self.msg = self.apply_format(&p, &edits);
            }
            Event::Failed { message, .. } => self.msg = message,
            Event::References { locations, .. } => self.show_locations(locations),
            Event::Symbols { items, .. } => self.show_symbol_list(items),
            Event::Actions { actions, .. } => self.show_action_list(actions),
            Event::Rename { edit, .. } => {
                if edit.is_empty() {
                    self.msg = "The server made no change.".into();
                } else {
                    let (n, files) = self.apply_file_edits(edit);
                    self.msg = format!("Renamed: {n} changes in {files} files. Save them to keep them.");
                }
            }
            _ => {}
        }
        if save_after {
            self.request_save();
        }
    }

    fn apply_format(&mut self, p: &Pending, edits: &[TextEdit]) -> String {
        let Some(d) = self.docs.iter_mut().find(|d| d.id == p.doc) else { return String::new() };
        if d.buf.version() != p.version {
            return "The text changed while the server worked. Format again.".into();
        }
        let n = d.buf.edit_ranges(char_ranges(&d.buf, edits));
        if p.ask == Ask::FormatSave { String::new() } else if n == 0 { "Already formatted.".into() } else { "Formatted.".into() }
    }

    /// Apply the edits of a server to the files. A file that is not open opens in a new tab and stays unsaved.
    /// It returns the number of edits and the number of files.
    pub(super) fn apply_file_edits(&mut self, files: Vec<FileEdit>) -> (usize, usize) {
        let back = self.active;
        let (mut edits, mut touched) = (0, 0);
        for f in files {
            let i = match self.docs.iter().position(|d| lsp_path(d).as_deref() == Some(&f.path) || d.buf.path.as_deref() == Some(&f.path)) {
                Some(i) => i,
                None => {
                    self.open_file(f.path.clone());
                    self.active
                }
            };
            let d = &mut self.docs[i];
            let n = d.buf.edit_ranges(char_ranges(&d.buf, &f.edits));
            if n > 0 {
                edits += n;
                touched += 1;
            }
        }
        if back < self.docs.len() {
            self.select_tab(back);
        }
        (edits, touched)
    }

    fn open_list(&mut self, title: &'static str, rows: Vec<(String, String)>, entries: Vec<Entry>) {
        self.overlay = Some(Overlay::List(Box::new(ListUi { picker: Picker::new(title, rows), entries })));
    }

    fn show_locations(&mut self, locations: Vec<Location>) {
        if locations.is_empty() {
            self.msg = "No references found.".into();
            return;
        }
        let (mut rows, mut entries) = (vec![], vec![]);
        for l in locations {
            let text = std::fs::read_to_string(&l.path).ok().and_then(|t| t.lines().nth(l.line).map(|s| s.trim().to_string())).unwrap_or_default();
            let col = std::fs::read_to_string(&l.path).ok().and_then(|t| t.lines().nth(l.line).map(|s| zein_lsp::char_col(s, l.col))).unwrap_or(0);
            rows.push((format!("{}:{}  {}", short(&l.path, &self.root), l.line + 1, text), String::new()));
            entries.push(Entry::Go(Place { path: l.path, line: l.line, col }));
        }
        self.open_list("References", rows, entries);
    }

    fn show_symbol_list(&mut self, items: Vec<Symbol>) {
        let Some(path) = self.docs[self.active].buf.path.clone() else { return };
        if items.is_empty() {
            self.msg = "No symbols in this file.".into();
            return;
        }
        let b = &self.docs[self.active].buf;
        let (mut rows, mut entries) = (vec![], vec![]);
        for s in items {
            let col = zein_lsp::char_col(&b.line_text(s.line.min(b.line_count() - 1)), s.col);
            rows.push((format!("{}{}", "  ".repeat(s.depth), s.name), s.kind));
            entries.push(Entry::Go(Place { path: path.clone(), line: s.line, col }));
        }
        self.open_list("Go to symbol", rows, entries);
    }

    fn show_action_list(&mut self, mut actions: Vec<CodeAction>) {
        if actions.is_empty() {
            self.msg = "No fixes here.".into();
            return;
        }
        actions.sort_by_key(|a| !a.preferred);
        let rows = actions.iter().map(|a| (a.title.clone(), if a.preferred { "preferred".to_string() } else { String::new() })).collect();
        let entries = actions.into_iter().map(|a| Entry::Fix(a.edit)).collect();
        self.open_list("Fixes", rows, entries);
    }

    /// Enter in a result list.
    pub(super) fn choose_entry(&mut self, ui: ListUi) {
        let Some(i) = ui.picker.selected() else { return };
        match ui.entries.into_iter().nth(i) {
            Some(Entry::Go(place)) => {
                self.remember();
                self.jump_to(place);
            }
            Some(Entry::Fix(edit)) => {
                let (n, files) = self.apply_file_edits(edit);
                self.msg = format!("Fixed: {n} changes in {files} files.");
            }
            None => {}
        }
        self.focus = Focus::Editor;
    }

    /// Look at the request that waits. It gives up after a while, and a format before a save saves anyway.
    pub(super) fn tick_pending(&mut self) {
        let Some(p) = &self.pending else { return };
        let limit = if p.ask == Ask::FormatSave { WAIT_SAVE } else { WAIT };
        if p.started.elapsed() < limit {
            return;
        }
        let save = p.ask == Ask::FormatSave;
        self.pending = None;
        self.msg = "The server did not answer.".into();
        if save {
            self.request_save();
        }
    }

    pub(super) fn pending_delay(&self) -> Option<Duration> {
        self.pending.as_ref().map(|p| if p.ask == Ask::FormatSave { WAIT_SAVE } else { WAIT }.saturating_sub(p.started.elapsed()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::Path;

    fn app(dir: &Path, files: &[(&str, &str)]) -> App {
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        App::new(files.iter().map(|(n, _)| dir.join(n)).collect(), Config::parse("").0)
    }

    fn edit(start: (usize, usize), end: (usize, usize), text: &str) -> TextEdit {
        TextEdit { start, end, text: text.into() }
    }

    fn wait(app: &mut App, ask: Ask, id: u64) {
        let d = &app.docs[app.active];
        app.pending = Some(Pending { id, ask, doc: d.id, version: d.buf.version(), started: Instant::now() });
    }

    #[test]
    fn server_columns_count_utf16_and_a_late_line_means_the_end() {
        let b = Buffer::from_str("a😀b\nxy\n");
        // "😀" is two UTF-16 units: column 3 is before "b" (char 2).
        let r = char_ranges(&b, &[edit((0, 3), (0, 4), "B"), edit((1, 0), (9, 0), "")]);
        assert_eq!(r[0], (2, 3, "B".to_string()));
        assert_eq!(r[1], (b.line_start(1), b.len_chars(), String::new()));
    }

    #[test]
    fn a_format_answer_changes_the_text_and_one_undo_restores_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "fn  main( ) {}\n")]);
        wait(&mut app, Ask::Format, 7);
        app.lsp_answer(Event::Format { id: 7, edits: vec![edit((0, 2), (0, 4), " "), edit((0, 8), (0, 11), "()")] });
        assert_eq!(app.docs[app.active].buf.text(), "fn main() {}\n");
        assert_eq!(app.msg, "Formatted.");
        app.docs[app.active].buf.undo();
        assert_eq!(app.docs[app.active].buf.text(), "fn  main( ) {}\n");
        assert!(app.pending.is_none());
    }

    #[test]
    fn a_format_answer_for_an_old_text_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "x\n")]);
        wait(&mut app, Ask::Format, 1);
        app.docs[app.active].buf.insert_str("typed ");
        app.lsp_answer(Event::Format { id: 1, edits: vec![edit((0, 0), (0, 1), "Y")] });
        assert_eq!(app.docs[app.active].buf.text(), "typed x\n");
        assert!(app.msg.contains("changed"), "{}", app.msg);
    }

    #[test]
    fn an_answer_with_another_id_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "x\n")]);
        wait(&mut app, Ask::Format, 1);
        app.lsp_answer(Event::Format { id: 2, edits: vec![edit((0, 0), (0, 1), "Y")] });
        assert_eq!(app.docs[app.active].buf.text(), "x\n");
        assert!(app.pending.is_some());
    }

    #[test]
    fn a_rename_changes_open_files_and_opens_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "let foo = 1;\nfoo + 1\n")]);
        std::fs::write(dir.path().join("b.rs"), "use foo;\n").unwrap();
        let (a, b) = (dir.path().join("a.rs"), dir.path().join("b.rs"));
        wait(&mut app, Ask::Rename, 3);
        app.lsp_answer(Event::Rename { id: 3, edit: vec![
            FileEdit { path: a, edits: vec![edit((0, 4), (0, 7), "bar"), edit((1, 0), (1, 3), "bar")] },
            FileEdit { path: b, edits: vec![edit((0, 4), (0, 7), "bar")] },
        ] });
        assert_eq!(app.docs[0].buf.text(), "let bar = 1;\nbar + 1\n");
        assert_eq!(app.docs.len(), 2, "the other file opened in a tab");
        assert_eq!(app.docs[1].buf.text(), "use bar;\n");
        assert!(app.docs[1].buf.is_dirty(), "it is not saved");
        assert_eq!(app.active, 0, "the tab that you were in stays active");
        assert!(app.msg.contains("3 changes in 2 files"), "{}", app.msg);
    }

    #[test]
    fn references_open_a_list_and_enter_jumps_to_the_place() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "one\ntwo\nthree\n"), ("b.rs", "x\n")]);
        let a = dir.path().join("a.rs");
        wait(&mut app, Ask::References, 4);
        app.lsp_answer(Event::References { id: 4, locations: vec![
            Location { path: a.clone(), line: 2, col: 1 },
            Location { path: a.clone(), line: 0, col: 0 },
        ] });
        let Some(Overlay::List(l)) = &app.overlay else { panic!("no list") };
        assert_eq!(l.picker.items.len(), 2);
        assert!(l.picker.items[0].0.ends_with("a.rs:3  three"), "{}", l.picker.items[0].0);
        app.select_tab(1);
        app.overlay_key(crossterm::event::KeyEvent::new(crossterm::event::KeyCode::Enter, crossterm::event::KeyModifiers::NONE));
        assert_eq!(app.active, 0);
        assert_eq!(app.docs[0].buf.line_col(), (2, 1));
        app.go_back();
        assert_eq!(app.active, 1, "go back returns to where the list started");
    }

    #[test]
    fn symbols_are_indented_by_depth_and_show_their_kind() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "struct A;\nimpl A { fn run() {} }\n")]);
        wait(&mut app, Ask::Symbols, 5);
        let sym = |name: &str, kind: &str, depth, line, col| Symbol { name: name.into(), kind: kind.into(), depth, line, col };
        app.lsp_answer(Event::Symbols { id: 5, items: vec![sym("A", "struct", 0, 0, 7), sym("run", "method", 1, 1, 14)] });
        let Some(Overlay::List(l)) = &app.overlay else { panic!("no list") };
        assert_eq!(l.picker.items, [("A".to_string(), "struct".to_string()), ("  run".to_string(), "method".to_string())]);
    }

    #[test]
    fn a_fix_applies_its_edit_and_the_preferred_one_comes_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "x\n")]);
        let a = dir.path().join("a.rs");
        let fix = |title: &str, text: &str, preferred| CodeAction { title: title.into(), edit: vec![FileEdit { path: a.clone(), edits: vec![edit((0, 0), (0, 1), text)] }], preferred };
        wait(&mut app, Ask::Actions, 6);
        app.lsp_answer(Event::Actions { id: 6, actions: vec![fix("Other", "O", false), fix("Best", "B", true)] });
        let Some(Overlay::List(l)) = &app.overlay else { panic!("no list") };
        assert_eq!(l.picker.items[0].0, "Best");
        app.overlay_key(crossterm::event::KeyEvent::new(crossterm::event::KeyCode::Enter, crossterm::event::KeyModifiers::NONE));
        assert_eq!(app.docs[0].buf.text(), "B\n");
    }

    #[test]
    fn an_error_from_the_server_shows_its_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "x\n")]);
        wait(&mut app, Ask::Rename, 8);
        app.lsp_answer(Event::Failed { id: 8, message: "cannot rename this".into() });
        assert_eq!(app.msg, "cannot rename this");
        assert!(app.pending.is_none());
    }

    #[test]
    fn rename_starts_with_the_word_under_the_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "let value = 1;\n")]);
        app.docs[app.active].buf.set_cursor_at(0, 6, false);
        app.start_rename();
        assert!(matches!(&app.overlay, Some(Overlay::Rename(n)) if n == "value"));
        app.overlay = None;
        app.docs[app.active].buf.set_cursor_at(0, 3, false);
        app.start_rename();
        assert!(matches!(&app.overlay, Some(Overlay::Rename(n)) if n == "let"), "just after a word counts");
        app.overlay = None;
        app.docs[app.active].buf.set_cursor_at(0, 11, false);
        app.start_rename();
        assert!(app.overlay.is_none());
        assert_eq!(app.msg, "Put the cursor on a name first.");
    }

    #[test]
    fn a_request_that_nobody_answers_gives_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("a.rs", "x\n")]);
        wait(&mut app, Ask::Symbols, 9);
        app.pending.as_mut().unwrap().started = Instant::now() - Duration::from_secs(11);
        app.tick_pending();
        assert!(app.pending.is_none());
        assert_eq!(app.msg, "The server did not answer.");
    }

    #[test]
    fn a_file_without_a_server_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &[("notes.txt", "x\n")]);
        app.format_file();
        assert_eq!(app.msg, "No language server for this file.");
        app.msg.clear();
        app.find_references();
        assert_eq!(app.msg, "No language server for this file.");
    }
}
