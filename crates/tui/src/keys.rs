use super::{App, Buffer, Doc, Focus, Pane, Req, config::Config, icons};
use super::overlay::{Overlay, Picker, SearchBar};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::{io::{self, Write}, sync::{Arc, atomic::AtomicBool}};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Cmd {
    Save,
    NewTab,
    CloseTab,
    Quit,
    Undo,
    Redo,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Find,
    Replace,
    Regex,
    NewFile,
    NewFolder,
    GotoLine,
    Duplicate,
    SelectNext,
    MoveUp,
    MoveDown,
    Indent,
    Unindent,
    DeleteWordLeft,
    ToggleSidebar,
    FocusSidebar,
    SidebarWider,
    SidebarNarrower,
    Run,
    RunTarget,
    Settings,
    PrevTab,
    NextTab,
    Files,
    Palette,
    Search,
    Theme,
    Tutorial,
    Definition,
    Hover,
    Complete,
    NextProblem,
    Split,
    NextPane,
    ClosePane,
}

/// Every command with its name and key. The palette shows this list.
pub(super) const COMMANDS: &[(Cmd, &str, &str)] = &[
    (Cmd::Save, "Save file", "Ctrl+S"),
    (Cmd::Files, "Go to file", "Ctrl+P"),
    (Cmd::Palette, "Command palette", "Ctrl+K"),
    (Cmd::Search, "Search in project", "Ctrl+T"),
    (Cmd::Find, "Find", "Ctrl+F"),
    (Cmd::Replace, "Find and replace", "Ctrl+R"),
    (Cmd::Regex, "Find with regular expressions on or off", "Alt+R"),
    (Cmd::NewFile, "New file", "Alt+N"),
    (Cmd::NewFolder, "New folder", ""),
    (Cmd::GotoLine, "Go to line", "Ctrl+G"),
    (Cmd::Undo, "Undo", "Ctrl+Z"),
    (Cmd::Redo, "Redo", "Ctrl+Y"),
    (Cmd::Copy, "Copy", "Ctrl+C"),
    (Cmd::Cut, "Cut", "Ctrl+X"),
    (Cmd::Paste, "Paste", "Ctrl+V"),
    (Cmd::SelectAll, "Select all", "Ctrl+A"),
    (Cmd::SelectNext, "Select the next match, add a cursor", "Ctrl+D"),
    (Cmd::Duplicate, "Duplicate line", "Ctrl+Shift+D or Alt+Shift+Down"),
    (Cmd::MoveUp, "Move line up", "Alt+Up"),
    (Cmd::MoveDown, "Move line down", "Alt+Down"),
    (Cmd::Indent, "Indent lines", "Tab"),
    (Cmd::Unindent, "Unindent lines", "Shift+Tab"),
    (Cmd::DeleteWordLeft, "Delete word left", "Ctrl+Backspace"),
    (Cmd::NewTab, "New tab", "Ctrl+N"),
    (Cmd::CloseTab, "Close tab", "Ctrl+W"),
    (Cmd::PrevTab, "Previous tab", "Ctrl+PageUp"),
    (Cmd::NextTab, "Next tab", "Ctrl+PageDown"),
    (Cmd::ToggleSidebar, "Show or hide the sidebar", "Ctrl+B"),
    (Cmd::FocusSidebar, "Move focus between sidebar and editor", "Ctrl+E"),
    (Cmd::SidebarWider, "Make the sidebar wider", "Alt+."),
    (Cmd::SidebarNarrower, "Make the sidebar narrower", "Alt+,"),
    (Cmd::Run, "Run the file or the project", "F5"),
    (Cmd::RunTarget, "Choose what the run button starts", "Shift+F5"),
    (Cmd::Settings, "Open the settings file", ""),
    (Cmd::Definition, "Go to definition", "F12"),
    (Cmd::Hover, "Show information about the code", "F2"),
    (Cmd::Complete, "Complete the word", "Ctrl+Space"),
    (Cmd::NextProblem, "Go to next problem", "F8"),
    (Cmd::Split, "Split the editor", "Ctrl+O"),
    (Cmd::NextPane, "Move to the next pane", "F6"),
    (Cmd::ClosePane, "Close the pane", ""),
    (Cmd::Theme, "Switch theme", ""),
    (Cmd::Tutorial, "Open the tutorial", ""),
    (Cmd::Quit, "Quit", "Ctrl+Q"),
];

impl Cmd {
    /// A command that works on the text of the active tab.
    fn is_editor(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Undo | Redo
                | SelectAll
                | Copy
                | Cut
                | Paste
                | Find
                | Replace
                | Regex
                | GotoLine
                | Duplicate
                | SelectNext
                | MoveUp
                | MoveDown
                | Indent
                | Unindent
                | DeleteWordLeft
                | Definition
                | Hover
                | Complete
                | NextProblem
        )
    }
}

/// Does this key edit at every cursor? These keys do, and they keep the cursors.
fn edits_all_cursors(k: &KeyEvent, command: Option<Cmd>) -> bool {
    let plain = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match command {
        Some(cmd) => matches!(cmd, Cmd::SelectNext | Cmd::Paste),
        None => plain && matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete | KeyCode::Enter | KeyCode::Tab),
    }
}

fn key_cmd(k: &KeyEvent) -> Option<Cmd> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    let shift = k.modifiers.contains(KeyModifiers::SHIFT);
    Some(match k.code {
        KeyCode::F(1) => Cmd::Palette,
        KeyCode::F(2) => Cmd::Hover,
        KeyCode::F(5) if shift => Cmd::RunTarget,
        KeyCode::F(5) => Cmd::Run,
        KeyCode::F(8) => Cmd::NextProblem,
        KeyCode::F(6) => Cmd::NextPane,
        KeyCode::F(12) => Cmd::Definition,
        KeyCode::BackTab => Cmd::Unindent,
        KeyCode::Char('r') if alt && !ctrl => Cmd::Regex,
        KeyCode::Char('n') if alt && !ctrl => Cmd::NewFile,
        KeyCode::Char('.') if alt && !ctrl => Cmd::SidebarWider,
        KeyCode::Char(',') if alt && !ctrl => Cmd::SidebarNarrower,
        KeyCode::Char('d' | 'D') if ctrl && k.modifiers.contains(KeyModifiers::SHIFT) => Cmd::Duplicate,
        KeyCode::Down if alt && k.modifiers.contains(KeyModifiers::SHIFT) => Cmd::Duplicate,
        KeyCode::Up if alt => Cmd::MoveUp,
        KeyCode::Down if alt => Cmd::MoveDown,
        KeyCode::PageUp if ctrl => Cmd::PrevTab,
        KeyCode::PageDown if ctrl => Cmd::NextTab,
        KeyCode::Backspace if ctrl || alt => Cmd::DeleteWordLeft,
        KeyCode::Char(c) if ctrl && !k.modifiers.contains(KeyModifiers::SHIFT) => match c {
            'q' => Cmd::Quit,
            's' => Cmd::Save,
            'c' => Cmd::Copy,
            'x' => Cmd::Cut,
            'v' => Cmd::Paste,
            'z' => Cmd::Undo,
            'y' => Cmd::Redo,
            'a' => Cmd::SelectAll,
            'w' => Cmd::CloseTab,
            'n' => Cmd::NewTab,
            'b' => Cmd::ToggleSidebar,
            'e' => Cmd::FocusSidebar,
            'f' => Cmd::Find,
            'r' => Cmd::Replace,
            'g' => Cmd::GotoLine,
            'd' => Cmd::SelectNext,
            'p' => Cmd::Files,
            't' => Cmd::Search,
            'o' => Cmd::Split,
            ' ' => Cmd::Complete,
            'k' => Cmd::Palette,
            _ => return None,
        },
        _ => return None,
    })
}

impl App {
    pub(super) fn on_key(&mut self, mut k: KeyEvent) {
        if k.kind != KeyEventKind::Press {
            return;
        }
        if !self.keyboard_enhanced && k.code == KeyCode::Char('h') && k.modifiers == KeyModifiers::CONTROL {
            k.code = KeyCode::Backspace;
            k.modifiers = KeyModifiers::NONE;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let armed = std::mem::take(&mut self.confirm);
        self.msg.clear();
        let command = key_cmd(&k);
        if command != Some(Cmd::Save) {
            self.save_confirm = None;
        }

        if self.overlay.is_some() {
            return self.overlay_key(k);
        }
        if self.start.is_some() && self.start_key(k) {
            return;
        }
        // Only an edit keeps the extra cursors. Any other key goes back to one cursor.
        if self.focus == Focus::Editor && !self.docs[self.active].buf.extra_selections().is_empty() && !edits_all_cursors(&k, command) {
            self.doc().buf.collapse_cursors();
        }
        if let Some(cmd) = command {
            if !(cmd.is_editor() && self.focus == Focus::Sidebar) {
                self.run(cmd, armed);
            }
            return;
        }

        if self.focus == Focus::Sidebar {
            match k.code {
                KeyCode::Up => self.sel = self.sel.saturating_sub(1),
                KeyCode::Down => self.sel = (self.sel + 1).min(self.tree.len().saturating_sub(1)),
                KeyCode::Enter if !self.tree.is_empty() => self.activate(self.sel),
                KeyCode::Esc => self.focus = Focus::Editor,
                _ => {}
            }
            return;
        }

        let page = self.edit_area.height.max(1) as usize;
        let (unit, pairs) = (self.cfg.indent_unit(), self.cfg.auto_pairs);
        let b = &mut self.doc().buf;
        match k.code {
            KeyCode::Char(c) if !ctrl && !alt && pairs => b.type_char(c),
            KeyCode::Char(c) if !ctrl && !alt => b.insert_str(c.encode_utf8(&mut [0; 4])),
            KeyCode::Enter => b.insert_newline(&unit),
            KeyCode::Tab if b.selected_text().is_some_and(|t| t.contains('\n')) => b.indent_lines(&unit),
            KeyCode::Tab => b.insert_str(&unit),
            KeyCode::Left if ctrl || alt => b.word_left(shift),
            KeyCode::Right if ctrl || alt => b.word_right(shift),
            KeyCode::Backspace => b.backspace(),
            KeyCode::Delete => b.delete_forward(),
            KeyCode::Left => b.left(shift),
            KeyCode::Right => b.right(shift),
            KeyCode::Up => b.up(shift),
            KeyCode::Down => b.down(shift),
            KeyCode::Home => b.home(),
            KeyCode::End => b.end(),
            KeyCode::PageUp => (0..page).for_each(|_| b.up(shift)),
            KeyCode::PageDown => (0..page).for_each(|_| b.down(shift)),
            _ => return,
        }
        self.follow_cursor();
    }

    /// Run a command. `armed` is true if the user pressed the same key twice (quit, close tab).
    pub(super) fn run(&mut self, cmd: Cmd, armed: bool) {
        if cmd != Cmd::Save {
            self.save_confirm = None;
        }
        if cmd.is_editor() {
            self.focus = Focus::Editor;
        }
        match cmd {
            Cmd::Quit => {
                if self.docs.iter().any(|d| d.saving) {
                    self.msg = "Save in progress.".into();
                } else if self.docs.iter().any(|d| d.buf.is_dirty()) && !armed {
                    self.msg = "Unsaved changes. Press Ctrl+Q again to quit.".into();
                    self.confirm = true;
                } else {
                    self.quit = true;
                }
            }
            Cmd::Save => self.request_save(),
            Cmd::Copy | Cmd::Cut => {
                if let Some(text) = self.doc().buf.selected_text() {
                    copy_to_terminal(&text);
                    if cmd == Cmd::Cut {
                        self.doc().buf.backspace();
                    }
                    self.clip = text;
                }
            }
            Cmd::Paste => {
                let text = self.clip.clone();
                self.paste(&text);
            }
            Cmd::Undo => self.doc().buf.undo(),
            Cmd::Redo => self.doc().buf.redo(),
            Cmd::DeleteWordLeft => self.doc().buf.delete_word_left(),
            Cmd::SelectAll => self.doc().buf.select_all(),
            Cmd::Duplicate => self.doc().buf.duplicate_lines(),
            Cmd::SelectNext => {
                if !self.doc().buf.select_next() {
                    self.msg = "No more matches.".into();
                }
            }
            Cmd::MoveUp => self.doc().buf.move_lines_up(),
            Cmd::MoveDown => self.doc().buf.move_lines_down(),
            Cmd::Indent => {
                let unit = self.cfg.indent_unit();
                self.doc().buf.indent_lines(&unit);
            }
            Cmd::Unindent => {
                let width = if self.cfg.use_tabs { 1 } else { self.cfg.tab_size };
                self.doc().buf.unindent_lines(width);
            }
            Cmd::CloseTab => self.close_tab(self.active, armed),
            Cmd::NewTab => {
                self.docs.push(Doc::new(Buffer::from_str("")));
                self.select_tab(self.docs.len() - 1);
            }
            Cmd::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                self.focus = Focus::Editor;
            }
            Cmd::FocusSidebar => {
                self.sidebar = true;
                self.focus = if self.focus == Focus::Editor { Focus::Sidebar } else { Focus::Editor };
            }
            Cmd::SidebarWider | Cmd::SidebarNarrower => {
                self.sidebar = true;
                let width = if cmd == Cmd::SidebarWider { self.side_width + 4 } else { self.side_width.saturating_sub(4) };
                self.side_width = super::draw::clamp_sidebar(width, self.body.width);
            }
            Cmd::Tutorial => self.open_tutorial(),
            Cmd::Definition => self.lsp_request(Req::Definition),
            Cmd::Hover => self.lsp_request(Req::Hover),
            Cmd::Complete => self.lsp_request(Req::Completion),
            Cmd::NextProblem => self.next_problem(),
            Cmd::Split => {
                if self.panes.len() < 4 {
                    let id = (0..4).find(|id| self.panes.iter().all(|p| p.id != *id)).unwrap();
                    let d = &mut self.docs[self.active];
                    d.buf.copy_cursor_to(id);
                    let pane = Pane { id, doc: self.active, sx: d.sx, sy: d.sy };
                    self.panes.insert(self.pane + 1, pane);
                    self.focus_pane(self.pane + 1);
                } else {
                    self.msg = "Four panes is the most.".into();
                }
            }
            Cmd::NextPane => self.focus_pane((self.pane + 1) % self.panes.len()),
            Cmd::ClosePane => {
                if self.panes.len() > 1 {
                    let closed = self.panes.remove(self.pane);
                    for d in &mut self.docs {
                        d.buf.forget_cursor(closed.id);
                    }
                    self.show_pane(self.pane.saturating_sub(1));
                } else {
                    self.msg = "There is only one pane.".into();
                }
            }
            Cmd::Theme => {
                self.cfg.theme = self.cfg.theme.next().tinted(self.terminal_bg);
                self.msg = format!("Theme: {}. Set theme = \"{}\" in the config file to keep it.", self.cfg.theme.name, self.cfg.theme.name);
            }
            Cmd::PrevTab => self.select_tab((self.active + self.docs.len() - 1) % self.docs.len()),
            Cmd::NextTab => self.select_tab((self.active + 1) % self.docs.len()),
            Cmd::Find | Cmd::Replace => self.open_find(cmd == Cmd::Replace),
            Cmd::Regex => {
                self.toggle_regex();
                self.open_find(false);
            }
            Cmd::Search => {
                let query = match self.doc().buf.selected_text() {
                    Some(t) if !t.contains('\n') => t,
                    _ => String::new(),
                };
                let mut sb = SearchBar { query, ran: String::new(), hits: vec![], sel: 0, rx: None, cancel: Arc::new(AtomicBool::new(false)) };
                if !sb.query.is_empty() {
                    sb.start();
                }
                self.overlay = Some(Overlay::Search(sb));
            }
            Cmd::Run => {
                let file = self.docs[self.active].buf.path.clone();
                let target = self.target.clone().or_else(|| icons::targets(file.as_deref(), &self.root).into_iter().next());
                match target {
                    Some(t) => self.run_request = Some((t.program, t.args)),
                    None => self.msg = "Nothing to run here. Press Shift+F5 to see the targets.".into(),
                }
            }
            Cmd::RunTarget => {
                let file = self.docs[self.active].buf.path.clone();
                let list = icons::targets(file.as_deref(), &self.root);
                if list.is_empty() {
                    self.msg = "No run targets in this project.".into();
                } else {
                    let items = list.iter().map(|t| (t.label.clone(), if self.target.as_ref() == Some(t) { "selected".to_string() } else { String::new() })).collect();
                    self.overlay = Some(Overlay::Targets(Picker::new("Run target", items), list));
                }
            }
            Cmd::Settings => match Config::path() {
                Some(path) => {
                    if !path.exists() {
                        if let Some(dir) = path.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(&path, "");
                    }
                    self.open_file(path);
                }
                None => self.msg = "Cannot find the settings folder.".into(),
            },
            Cmd::NewFile | Cmd::NewFolder => self.ask_new_entry(cmd == Cmd::NewFolder),
            Cmd::GotoLine => self.overlay = Some(Overlay::Goto(String::new())),
            Cmd::Palette => {
                let mut items: Vec<(String, String)> = COMMANDS.iter().map(|&(_, name, key)| (name.to_string(), key.to_string())).collect();
                items.extend(self.plugins.commands().into_iter().map(|n| (n, "plugin".to_string())));
                self.overlay = Some(Overlay::Palette(Picker::new("Command palette", items)));
            }
            Cmd::Files => self.open_picker(),
        }
        if cmd.is_editor() {
            self.follow_cursor();
        }
    }

    /// The mouse moved. Returns true if it is over something else now, so the screen needs a redraw.
    pub(super) fn on_hover(&mut self, m: MouseEvent) -> bool {
        let (x, y) = (m.column, m.row);
        let region = |app: &App| -> u32 {
            if app.overlay.is_some() {
                return 0;
            }
            if app.start.is_some() {
                return app.start_rows.iter().position(|(row, _)| *row == y).map_or(0, |i| 2000 + i as u32);
            }
            match y {
                0 => app.top_hits.iter().position(|&(s, e, _)| x >= s && x < e).map_or(0, |i| 1 + i as u32),
                1 => app.tab_hits.iter().position(|&(s, e)| x >= s && x < e).map_or(0, |i| 100 + i as u32),
                _ if app.sidebar && app.side_area.contains((x, y).into()) => 1000 + (y - app.side_area.y) as u32,
                _ => 0,
            }
        };
        let before = region(self);
        self.hover = (x, y);
        let after = region(self);
        if after >= 2000 && let Some(start) = &mut self.start {
            let hit = self.start_rows[after as usize - 2000].1;
            if let Some(n) = start.hits().iter().position(|h| *h == hit) {
                start.sel = n;
            }
        }
        before != after
    }

    pub(super) fn on_mouse(&mut self, m: MouseEvent) {
        if self.overlay.is_some() {
            return;
        }
        let (x, y) = (m.column, m.row);
        if self.start.is_some() {
            if m.kind == MouseEventKind::Down(MouseButton::Left)
                && let Some(i) = self.start_rows.iter().position(|(row, _)| *row == y)
                && let Some(start) = &mut self.start
            {
                start.sel = start.hits().iter().position(|h| *h == self.start_rows[i].1).unwrap_or(0);
                self.start_choose();
            }
            return;
        }
        let armed = std::mem::take(&mut self.confirm);
        self.save_confirm = None;
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let right = self.cfg.sidebar_right;
                let border = if right { self.side_area.x.saturating_sub(1) } else { self.side_area.right() };
                if self.sidebar && x == border && y >= self.body.y && y < self.body.bottom() {
                    self.side_drag = true;
                } else if y == 0 {
                    if let Some(&(_, _, cmd)) = self.top_hits.iter().find(|&&(s, e, _)| x >= s && x < e) {
                        self.run(cmd, armed);
                    }
                } else if y == 1 {
                    let hit = self.tab_hits.iter().position(|&(s, e)| x >= s && x < e);
                    if let Some(i) = hit {
                        if i == self.active && x + 4 >= self.tab_hits[i].1 {
                            self.close_tab(i, armed);
                        } else {
                            self.select_tab(i);
                        }
                    }
                } else if self.sidebar && self.side_area.contains((x, y).into()) {
                    self.focus = Focus::Sidebar;
                    let i = self.side_off + (y - self.side_area.y) as usize;
                    if i < self.tree.len() {
                        self.sel = i;
                        self.activate(i);
                    }
                } else if let Some(i) = self.pane_rects.iter().position(|r| r.contains((x, y).into())) {
                    if i != self.pane {
                        self.focus_pane(i);
                    }
                    self.focus = Focus::Editor;
                    self.doc().buf.collapse_cursors();
                    self.place_cursor(x, y, false);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) if self.side_drag => {
                self.side_width = super::draw::drag_width(self.body, self.cfg.sidebar_right, x);
            }
            MouseEventKind::Up(MouseButton::Left) => self.side_drag = false,
            MouseEventKind::Drag(MouseButton::Left) if self.focus == Focus::Editor => {
                self.place_cursor(x, y, true);
            }
            MouseEventKind::ScrollDown => {
                let d = self.doc();
                d.sy = (d.sy + 3).min(d.buf.line_count() - 1);
            }
            MouseEventKind::ScrollUp => {
                let d = self.doc();
                d.sy = d.sy.saturating_sub(3);
            }
            _ => {}
        }
    }

    fn place_cursor(&mut self, x: u16, y: u16, select: bool) {
        let (a, g) = (self.edit_area, self.gutter);
        let tab = self.cfg.tab_size;
        let d = self.doc();
        let line = (d.sy + y.saturating_sub(a.y) as usize).min(d.buf.line_count() - 1);
        let cell = d.sx + x.saturating_sub(a.x + g) as usize;
        let col = super::width::char_at(&d.buf.line_text(line), cell, tab);
        d.buf.set_cursor_at(line, col, select);
        self.follow_cursor();
    }
}

/// Copy text to the system clipboard with the OSC 52 terminal code.
fn copy_to_terminal(text: &str) {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("\x1b]52;c;");
    for c in text.as_bytes().chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out.push('\x07');
    let mut o = io::stdout();
    let _ = o.write_all(out.as_bytes()).and_then(|_| o.flush());
}
