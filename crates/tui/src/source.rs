//! The Git changes. One state serves two views: a list in the sidebar and a full view with the diff.

use super::{App, Focus, config::Color, draw::ellipsis, git::{self, Change, Op}, overlay::Overlay};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Row {
    Head(&'static str, usize),
    File { idx: usize, staged: bool },
}

/// What the app must do after a key.
pub(super) enum Act {
    None,
    Close,
    OpenFull,
    /// The selected file changed. The full view needs its diff.
    Diff,
    Do(Op),
}

#[derive(Default)]
pub(super) struct Source {
    /// The sidebar shows the changes and not the files.
    pub side: bool,
    pub changes: Vec<Change>,
    /// The selected row, or 0 when no file exists.
    pub sel: usize,
    /// The first row that the sidebar shows.
    pub off: usize,
    pub message: String,
    pub typing: bool,
    pub diff: Vec<String>,
    pub diff_for: Option<(String, bool)>,
    pub graph: bool,
    pub log: Vec<git::Entry>,
    /// The scroll of the diff, or of the graph.
    pub scroll: usize,
    pub note: String,
    pub error: bool,
}

impl Source {
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        for (staged, name) in [(true, "Staged"), (false, "Changes")] {
            let idx: Vec<_> = (0..self.changes.len()).filter(|&i| if staged { self.changes[i].staged() } else { self.changes[i].unstaged() }).collect();
            if !idx.is_empty() {
                rows.push(Row::Head(name, idx.len()));
                rows.extend(idx.into_iter().map(|idx| Row::File { idx, staged }));
            }
        }
        rows
    }

    /// The path and the group of the selected file.
    pub fn selected(&self) -> Option<(String, bool)> {
        match self.rows().get(self.sel) {
            Some(&Row::File { idx, staged }) => Some((self.changes[idx].path.clone(), staged)),
            _ => None,
        }
    }

    pub fn set_changes(&mut self, changes: Vec<Change>) {
        let before = self.selected();
        self.changes = changes;
        let rows = self.rows();
        let find = |staged: Option<bool>, path: &str| rows.iter().position(|r| matches!(r, Row::File { idx, staged: s } if self.changes[*idx].path == path && staged.is_none_or(|g| g == *s)));
        self.sel = before
            .and_then(|(path, staged)| find(Some(staged), &path).or_else(|| find(None, &path)))
            .or_else(|| rows.iter().position(|r| matches!(r, Row::File { .. })))
            .unwrap_or(0);
    }

    /// Keep the selected row inside the window of `height` rows.
    pub fn show(&mut self, height: usize) {
        let height = height.max(1);
        if self.sel < self.off {
            self.off = self.sel;
        } else if self.sel >= self.off + height {
            self.off = self.sel + 1 - height;
        }
        self.off = self.off.min(self.rows().len().saturating_sub(height));
    }

    pub fn committed(&mut self) {
        self.message.clear();
        self.typing = false;
    }

    fn step(&mut self, down: bool) -> bool {
        let rows = self.rows();
        let files = rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::File { .. })).map(|(i, _)| i);
        let next = if down { files.filter(|&i| i > self.sel).min() } else { files.filter(|&i| i < self.sel).max() };
        next.is_some_and(|i| std::mem::replace(&mut self.sel, i) != i)
    }

    fn all(&self, staged: bool) -> Vec<String> {
        self.changes.iter().filter(|c| if staged { c.staged() } else { c.unstaged() }).map(|c| c.path.clone()).collect()
    }

    fn commit(&mut self) -> Act {
        self.error = true;
        if self.message.trim().is_empty() {
            self.note = "Write a commit message.".into();
        } else if !self.changes.iter().any(Change::staged) {
            self.note = "Stage a file first.".into();
        } else {
            self.error = false;
            self.note.clear();
            return Act::Do(Op::Commit(self.message.clone()));
        }
        Act::None
    }

    /// Handle a key. `full` is true in the full view.
    pub fn key(&mut self, k: KeyEvent, full: bool) -> Act {
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if self.typing {
            match k.code {
                KeyCode::Esc | KeyCode::Tab => self.typing = false,
                KeyCode::Enter if alt => self.message.push('\n'),
                KeyCode::Enter => return self.commit(),
                KeyCode::Backspace => drop(self.message.pop()),
                KeyCode::Char(c) if !ctrl && !alt => self.message.push(c),
                _ => {}
            }
            return Act::None;
        }
        match k.code {
            KeyCode::Esc => return Act::Close,
            KeyCode::Char('g') if self.graph => self.graph = false,
            KeyCode::Char('g') => {
                self.graph = true;
                self.scroll = 0;
                if !full {
                    return Act::OpenFull;
                }
            }
            KeyCode::Down | KeyCode::Up if self.graph => {
                self.scroll = if k.code == KeyCode::Down { (self.scroll + 1).min(self.log.len().saturating_sub(1)) } else { self.scroll.saturating_sub(1) };
            }
            KeyCode::PageDown | KeyCode::PageUp => {
                let max = if self.graph { self.log.len() } else { self.diff.len() }.saturating_sub(1);
                self.scroll = if k.code == KeyCode::PageDown { (self.scroll + 10).min(max) } else { self.scroll.saturating_sub(10) };
            }
            KeyCode::Down | KeyCode::Up => {
                if self.step(k.code == KeyCode::Down) {
                    self.scroll = 0;
                    return if full { Act::Diff } else { Act::None };
                }
            }
            KeyCode::Enter if !full => return Act::OpenFull,
            KeyCode::Enter | KeyCode::Tab | KeyCode::Char('c') => self.typing = true,
            KeyCode::Char(' ' | 's') => {
                if let Some((path, staged)) = self.selected() {
                    return Act::Do(if staged { Op::Unstage(vec![path]) } else { Op::Stage(vec![path]) });
                }
            }
            KeyCode::Char('a') => return Act::Do(Op::Stage(self.all(false))),
            KeyCode::Char('u') => return Act::Do(Op::Unstage(self.all(true))),
            _ => {}
        }
        Act::None
    }
}

fn letter(c: &Change, staged: bool) -> char {
    match (if staged { c.index } else { c.tree }, c.index) {
        ('?', _) => 'U',
        (l, _) => l,
    }
}

impl App {
    fn colour(&self, l: char) -> Color {
        let t = &self.cfg.theme;
        match l {
            'A' | 'U' => t.git_added,
            'D' => t.git_deleted,
            _ => t.git_modified,
        }
    }

    pub(super) fn source_ask(&mut self, op: Op) {
        self.git_pending += 1;
        self.git.request(git::Request::Op(op));
    }

    fn source_full(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Source))
    }

    fn source_diff(&mut self) {
        match self.source.selected() {
            Some((path, staged)) => self.source_ask(Op::Diff { path, staged }),
            None => (self.source.diff, self.source.diff_for) = (vec![], None),
        }
    }

    /// Show the changes in the sidebar, or the files again.
    pub(super) fn toggle_changes(&mut self) {
        self.source.side = !self.source.side;
        if self.source.side {
            self.sidebar = true;
            self.focus = Focus::Sidebar;
            self.source_ask(Op::Refresh);
        } else {
            self.focus = Focus::Editor;
        }
    }

    pub(super) fn open_commit_view(&mut self, graph: bool) {
        self.source.graph = graph;
        self.source.scroll = 0;
        self.overlay = Some(Overlay::Source);
        self.source_ask(Op::Refresh);
        self.source_ask(Op::Log);
        self.source_diff();
    }

    pub(super) fn source_key(&mut self, k: KeyEvent) {
        let full = self.source_full();
        let act = self.source.key(k, full);
        self.source_act(act);
    }

    fn source_act(&mut self, act: Act) {
        match act {
            Act::None => {}
            Act::Close if self.source_full() => self.overlay = None,
            Act::Close => self.focus = Focus::Editor,
            Act::OpenFull => self.open_commit_view(self.source.graph),
            Act::Diff => self.source_diff(),
            Act::Do(op) => self.source_ask(op),
        }
    }

    /// A click in the full view. `what` is what Go says it hit.
    pub(super) fn source_click(&mut self, what: &str, index: usize) {
        let was = self.source.selected();
        match what {
            "row" | "toggle" => {
                if matches!(self.source.rows().get(index), Some(Row::File { .. })) {
                    self.source.sel = index;
                    self.source.scroll = 0;
                    self.source.typing = false;
                    if what == "toggle" {
                        let act = self.source.key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE), true);
                        return self.source_act(act);
                    }
                }
            }
            "view" => {
                self.source.graph = index == 1;
                self.source.scroll = 0;
            }
            "message" => self.source.typing = true,
            "commit" => {
                self.source.typing = true;
                let act = self.source.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), true);
                return self.source_act(act);
            }
            _ => {}
        }
        if self.source.selected() != was {
            self.source_diff();
        }
    }

    /// A click in the sidebar, `row` rows below its top.
    pub(super) fn source_side_click(&mut self, row: usize, x: u16) {
        let list = (self.side_area.height as usize).saturating_sub(2);
        if row >= list {
            self.source.typing = true;
            return;
        }
        let i = self.source.off + row;
        if matches!(self.source.rows().get(i), Some(Row::File { .. })) {
            self.source.sel = i;
            self.source.typing = false;
            if x < self.side_area.x + 4 {
                self.source_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
            }
        }
    }

    pub(super) fn source_paste(&mut self, text: &str) -> bool {
        if !self.source.typing || !(self.source_full() || self.source.side && self.focus == Focus::Sidebar) {
            return false;
        }
        self.source.message.push_str(&text.replace("\r\n", "\n"));
        true
    }

    pub(super) fn source_done(&mut self, done: git::Done) {
        if let Some(e) = done.error {
            self.source.note = e.lines().next().unwrap_or("").to_string();
            self.source.error = true;
        } else if !done.note.is_empty() {
            self.source.note = format!("Committed {}", done.note);
            self.source.error = false;
            self.source.committed();
        }
        if done.changed {
            self.git_stale = true;
            self.docs.iter_mut().for_each(|d| d.git_stale = true);
            self.git_edit_all();
        }
        if let Some(changes) = done.changes {
            let before = self.source.selected();
            self.source.set_changes(changes);
            if self.source_full() && self.source.selected() != before {
                self.source_diff();
            }
        }
        if let Some((path, staged, text)) = done.diff
            && self.source.selected() == Some((path.clone(), staged))
        {
            self.source.diff = text.lines().take(5000).map(str::to_string).collect();
            self.source.diff_for = Some((path, staged));
        }
        if let Some(log) = done.log {
            self.source.log = log;
        }
    }

    fn git_edit_all(&mut self) {
        let now = Instant::now();
        self.docs.iter_mut().for_each(|d| d.git_edit = now);
    }

    /// The rows of the sidebar. The last two rows are the message box and a hint.
    pub(super) fn source_side(&mut self, rows: usize) -> Vec<Value> {
        let list = rows.saturating_sub(2);
        self.source.show(list);
        let t = &self.cfg.theme;
        let width = (self.side_area.width as usize).max(1);
        let line = |text: String, fg: Color, selected: bool| json!({"text": ellipsis(&text, width), "depth": 0, "fg": fg, "iconFg": Color::Reset, "selected": selected});
        let mut out = vec![];
        let all = self.source.rows();
        if all.is_empty() {
            out.push(line(" No changes".into(), t.gutter, false));
        }
        for (i, row) in all.iter().enumerate().skip(self.source.off).take(list) {
            out.push(match *row {
                Row::Head(name, n) => line(format!(" {name} ({n})"), t.accent, false),
                Row::File { idx, staged } => {
                    let c = &self.source.changes[idx];
                    let l = letter(c, staged);
                    json!({"text": ellipsis(&format!(" {l} {}", c.path), width), "depth": 0, "fg": self.colour(l), "iconFg": Color::Reset, "selected": i == self.source.sel})
                }
            });
        }
        out.resize(list, json!({"text": "", "depth": 0, "fg": t.fg, "iconFg": Color::Reset, "selected": false}));
        let message = self.source.message.replace('\n', "↵");
        let cursor = if self.source.typing { "▏" } else { "" };
        let box_text = if message.is_empty() && !self.source.typing { " ✎ Message (c)".to_string() } else { format!(" ✎ {message}{cursor}") };
        out.push(line(box_text, if self.source.typing { t.fg } else { t.gutter }, self.source.typing));
        let (hint, fg) = if self.source.note.is_empty() { (" Space stage · Enter open".to_string(), t.gutter) } else { (format!(" {}", self.source.note), if self.source.error { t.git_deleted } else { t.git_added }) };
        out.push(line(hint, fg, false));
        out.truncate(rows);
        out
    }

    /// The full view: the list, the diff or the graph, and the message box.
    pub(super) fn source_dialog(&self, _width: u16, height: u16) -> Value {
        let list = (height as usize).saturating_sub(4).max(1);
        let s = &self.source;
        let off = (s.sel + 1).saturating_sub(list).min(s.rows().len().saturating_sub(list));
        let rows: Vec<_> = s.rows().iter().enumerate().skip(off).take(list).map(|(i, r)| match *r {
            Row::Head(name, n) => json!({"kind":"head","text":format!("{name} ({n})")}),
            Row::File { idx, staged } => {
                let c = &s.changes[idx];
                json!({"kind":"file","status":letter(c, staged).to_string(),"text":c.path,"staged":staged,"selected":i == s.sel,"index":i})
            }
        }).collect();
        let diff: Vec<_> = s.diff.iter().skip(s.scroll).take(list).collect();
        let graph: Vec<_> = s.log.iter().skip(s.scroll).take(list).collect::<Vec<_>>().into_iter().map(|e| {
            json!({"graph":e.graph,"hash":e.hash,"refs":e.refs,"subject":e.subject,"author":e.author,"when":e.when})
        }).collect();
        let (path, staged) = s.diff_for.clone().unzip();
        json!({"kind":"source","title":format!("Source control   {}", self.branch),"list":rows,"offset":off,"rowsCount":list,
            "diff":diff,"diffTitle":path.map(|p| format!("{p}  ({})", if staged == Some(true) { "staged" } else { "changes" })).unwrap_or_default(),
            "graph":graph,"showGraph":s.graph,"query":s.message.replace('\n', "↵"),"field":i32::from(s.typing),"hint":s.note,"bad":s.error,
            "count":s.changes.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn change(path: &str, index: char, tree: char) -> Change {
        Change { path: path.into(), index, tree }
    }

    fn source() -> Source {
        let mut s = Source::default();
        s.set_changes(vec![change("a.rs", 'M', ' '), change("b.rs", ' ', 'M'), change("c.rs", 'M', 'M'), change("new.rs", '?', '?')]);
        s
    }

    #[test]
    fn the_rows_have_a_staged_group_and_a_changes_group() {
        let s = source();
        let rows = s.rows();
        assert_eq!(
            rows,
            vec![
                Row::Head("Staged", 2),
                Row::File { idx: 0, staged: true },
                Row::File { idx: 2, staged: true },
                Row::Head("Changes", 3),
                Row::File { idx: 1, staged: false },
                Row::File { idx: 2, staged: false },
                Row::File { idx: 3, staged: false },
            ]
        );
        assert_eq!(s.selected(), Some(("a.rs".to_string(), true)), "the first file is selected");
    }

    #[test]
    fn an_empty_group_has_no_header() {
        let mut s = Source::default();
        assert!(s.rows().is_empty());
        s.set_changes(vec![change("n.rs", '?', '?')]);
        assert_eq!(s.rows(), vec![Row::Head("Changes", 1), Row::File { idx: 0, staged: false }]);
    }

    #[test]
    fn the_arrows_skip_the_headers() {
        let mut s = source();
        s.key(key(KeyCode::Down), true);
        s.key(key(KeyCode::Down), true);
        assert_eq!(s.selected(), Some(("b.rs".to_string(), false)), "the header of Changes is skipped");
        s.key(key(KeyCode::Up), true);
        assert_eq!(s.selected(), Some(("c.rs".to_string(), true)));
        for _ in 0..10 {
            s.key(key(KeyCode::Down), true);
        }
        assert_eq!(s.selected(), Some(("new.rs".to_string(), false)), "it stops at the end");
        for _ in 0..10 {
            s.key(key(KeyCode::Up), true);
        }
        assert_eq!(s.selected(), Some(("a.rs".to_string(), true)), "it stops at the top");
    }

    #[test]
    fn space_stages_or_unstages_the_selected_file() {
        let mut s = source();
        assert!(matches!(s.key(key(KeyCode::Char(' ')), true), Act::Do(Op::Unstage(p)) if p == ["a.rs"]));
        s.key(key(KeyCode::Down), true);
        s.key(key(KeyCode::Down), true);
        assert!(matches!(s.key(key(KeyCode::Char(' ')), true), Act::Do(Op::Stage(p)) if p == ["b.rs"]));
    }

    #[test]
    fn a_and_u_move_every_file() {
        let mut s = source();
        assert!(matches!(s.key(key(KeyCode::Char('a')), true), Act::Do(Op::Stage(p)) if p == ["b.rs", "c.rs", "new.rs"]));
        assert!(matches!(s.key(key(KeyCode::Char('u')), true), Act::Do(Op::Unstage(p)) if p == ["a.rs", "c.rs"]));
    }

    #[test]
    fn typing_a_message_and_committing() {
        let mut s = source();
        assert!(matches!(s.key(key(KeyCode::Char('c')), true), Act::None));
        assert!(s.typing);
        for c in "feat: x".chars() {
            s.key(key(KeyCode::Char(c)), true);
        }
        s.key(key(KeyCode::Backspace), true);
        assert_eq!(s.message, "feat: ");
        s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT), true);
        s.key(key(KeyCode::Char('y')), true);
        assert_eq!(s.message, "feat: \ny");
        assert!(matches!(s.key(key(KeyCode::Enter), true), Act::Do(Op::Commit(m)) if m == "feat: \ny"));
        s.committed();
        assert!(s.message.is_empty() && !s.typing);
    }

    #[test]
    fn q_and_space_are_text_while_typing_and_escape_leaves_the_box() {
        let mut s = source();
        s.key(key(KeyCode::Tab), true);
        s.key(key(KeyCode::Char('q')), true);
        s.key(key(KeyCode::Char(' ')), true);
        assert_eq!(s.message, "q ");
        assert!(matches!(s.key(key(KeyCode::Esc), true), Act::None));
        assert!(!s.typing);
        assert!(matches!(s.key(key(KeyCode::Esc), true), Act::Close));
    }

    #[test]
    fn a_commit_needs_a_message_and_a_staged_file() {
        let mut s = Source::default();
        s.set_changes(vec![change("b.rs", ' ', 'M')]);
        s.key(key(KeyCode::Char('c')), true);
        assert!(matches!(s.key(key(KeyCode::Enter), true), Act::None));
        assert_eq!(s.note, "Write a commit message.");
        s.key(key(KeyCode::Char('x')), true);
        assert!(matches!(s.key(key(KeyCode::Enter), true), Act::None));
        assert_eq!(s.note, "Stage a file first.");
    }

    #[test]
    fn enter_in_the_side_pane_opens_the_full_view() {
        let mut s = source();
        assert!(matches!(s.key(key(KeyCode::Enter), false), Act::OpenFull));
        assert!(matches!(s.key(key(KeyCode::Char('g')), false), Act::OpenFull));
        assert!(s.graph, "g opens the graph");
    }

    #[test]
    fn the_graph_view_scrolls_and_g_goes_back() {
        let mut s = source();
        s.key(key(KeyCode::Char('g')), true);
        assert!(s.graph);
        s.log = (0..30).map(|i| git::Entry { subject: i.to_string(), ..Default::default() }).collect();
        s.key(key(KeyCode::Down), true);
        s.key(key(KeyCode::Down), true);
        assert_eq!(s.scroll, 2);
        s.key(key(KeyCode::Char('g')), true);
        assert!(!s.graph);
    }

    #[test]
    fn a_new_list_keeps_the_selected_file() {
        let mut s = source();
        s.key(key(KeyCode::Down), true);
        s.key(key(KeyCode::Down), true);
        s.key(key(KeyCode::Down), true);
        assert_eq!(s.selected(), Some(("c.rs".to_string(), false)));
        s.set_changes(vec![change("c.rs", ' ', 'M'), change("z.rs", '?', '?')]);
        assert_eq!(s.selected(), Some(("c.rs".to_string(), false)));
        s.set_changes(vec![change("z.rs", '?', '?')]);
        assert_eq!(s.selected(), Some(("z.rs".to_string(), false)), "the file is gone: the first file");
        s.set_changes(vec![]);
        assert_eq!(s.selected(), None);
    }
}
