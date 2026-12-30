use super::{App, Buffer, Doc, Focus, Req};
use super::overlay::{Overlay, Picker, SearchBar};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Clone, Copy, PartialEq, Debug)]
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
    FocusFiles,
    FocusEditor,
    Top,
    Bottom,
    SidebarWider,
    SidebarNarrower,
    Run,
    RunTarget,
    Read,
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
    Changes,
    CommitView,
    Graph,
    ToggleComment,
    MatchBracket,
    Back,
    Forward,
    Format,
    Rename,
    References,
    Actions,
    Symbols,
    Keymap,
    Blame,
    Wrap,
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
    (Cmd::FocusFiles, "Focus the files in the sidebar", "Ctrl+L or Alt+1"),
    (Cmd::FocusEditor, "Focus the editor", "Ctrl+U or Alt+2"),
    (Cmd::Top, "Go to the start of the file", "Ctrl+Home or Alt+Home"),
    (Cmd::Bottom, "Go to the end of the file", "Ctrl+End or Alt+End"),
    (Cmd::SidebarWider, "Make the sidebar wider", "Alt+."),
    (Cmd::SidebarNarrower, "Make the sidebar narrower", "Alt+,"),
    (Cmd::Run, "Run the file or the project", "F5"),
    (Cmd::RunTarget, "Choose the run target", "Shift+F5"),
    (Cmd::Read, "Read the Markdown file with leaf", "Alt+M"),
    (Cmd::Settings, "Settings", ""),
    (Cmd::Wrap, "Soft wrap on or off", ""),
    (Cmd::Keymap, "Edit the keymap file", ""),
    (Cmd::Definition, "Go to definition", "F12"),
    (Cmd::Hover, "Show information about the code", "F2"),
    (Cmd::ToggleComment, "Comment or uncomment the lines", "Ctrl+/"),
    (Cmd::MatchBracket, "Go to the matching bracket", "Ctrl+]"),
    (Cmd::Back, "Go back to the place before the jump", "Ctrl+O"),
    (Cmd::Forward, "Go forward again", "Ctrl+Shift+O"),
    (Cmd::Format, "Format the file (language server)", "F7"),
    (Cmd::Rename, "Rename the symbol (language server)", "F6"),
    (Cmd::References, "Find references (language server)", "Shift+F12"),
    (Cmd::Actions, "Show fixes and refactorings (language server)", "F4"),
    (Cmd::Symbols, "Go to a symbol in the file (language server)", "F9"),
    (Cmd::Complete, "Complete the word", "Ctrl+Space"),
    (Cmd::NextProblem, "Go to next problem", "F8"),
    (Cmd::Changes, "Git: show the changes in the sidebar", "Alt+G"),
    (Cmd::CommitView, "Git: open the commit view", "Alt+Shift+G"),
    (Cmd::Graph, "Git: show the commit graph", ""),
    (Cmd::Blame, "Git: blame, show who changed this line", ""),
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
                | Top
                | Bottom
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
                | ToggleComment
                | MatchBracket
                | Back
                | Forward
                | Format
                | Rename
                | References
                | Actions
                | Symbols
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
        KeyCode::F(12) if shift => Cmd::References,
        KeyCode::F(12) => Cmd::Definition,
        KeyCode::F(4) => Cmd::Actions,
        KeyCode::F(6) => Cmd::Rename,
        KeyCode::F(7) => Cmd::Format,
        KeyCode::F(9) => Cmd::Symbols,
        KeyCode::BackTab => Cmd::Unindent,
        // Ctrl+/ and Ctrl+] arrive as other chars in terminals without the keyboard protocol.
        KeyCode::Char('/' | '_' | '7') if ctrl => Cmd::ToggleComment,
        KeyCode::Char(']' | '5') if ctrl => Cmd::MatchBracket,
        KeyCode::Char('o' | 'O') if ctrl && shift => Cmd::Forward,
        KeyCode::Char('o') if ctrl => Cmd::Back,
        KeyCode::Char('1') if alt && !ctrl => Cmd::FocusFiles,
        KeyCode::Char('2') if alt && !ctrl => Cmd::FocusEditor,
        KeyCode::Home if ctrl || alt => Cmd::Top,
        KeyCode::End if ctrl || alt => Cmd::Bottom,
        KeyCode::Char(c @ ('g' | 'G')) if alt && !ctrl => if c == 'G' || shift { Cmd::CommitView } else { Cmd::Changes },
        KeyCode::Char('r') if alt && !ctrl => Cmd::Regex,
        KeyCode::Char('m') if alt && !ctrl => Cmd::Read,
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
            'l' => Cmd::FocusFiles,
            'u' => Cmd::FocusEditor,
            'f' => Cmd::Find,
            'r' => Cmd::Replace,
            'g' => Cmd::GotoLine,
            'd' => Cmd::SelectNext,
            'p' => Cmd::Files,
            't' => Cmd::Search,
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
        let command = self.keymap.lookup(&k).unwrap_or_else(|| key_cmd(&k));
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

        if self.focus == Focus::Sidebar && self.source.side {
            return self.source_key(k);
        }
        if self.focus == Focus::Sidebar {
            match k.code {
                KeyCode::Up => self.sel = self.sel.saturating_sub(1),
                KeyCode::Down => self.sel = (self.sel + 1).min(self.tree.len().saturating_sub(1)),
                KeyCode::Home => self.sel = 0,
                KeyCode::End => self.sel = self.tree.len().saturating_sub(1),
                KeyCode::PageUp => self.sel = self.sel.saturating_sub(10),
                KeyCode::PageDown => self.sel = (self.sel + 10).min(self.tree.len().saturating_sub(1)),
                KeyCode::Enter if !self.tree.is_empty() => self.activate(self.sel),
                KeyCode::Esc => self.focus = Focus::Editor,
                _ => {}
            }
            return;
        }

        if let KeyCode::Char(c) = k.code
            && !ctrl
            && !alt
        {
            self.type_editor_char(c);
            self.maybe_auto_complete(c);
            return;
        }
        self.cancel_completion();
        let page = self.edit_area.height.max(1) as usize;
        let wrap = self.cfg.soft_wrap;
        if wrap && matches!(k.code, KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown) {
            let down = matches!(k.code, KeyCode::Down | KeyCode::PageDown);
            let rows = if matches!(k.code, KeyCode::Up | KeyCode::Down) { 1 } else { page };
            (0..rows).for_each(|_| self.move_visual(down, shift));
            return self.follow_cursor();
        }
        let unit = self.cfg.indent_unit_for(self.docs[self.active].lang_name());
        let b = &mut self.doc().buf;
        match k.code {
            KeyCode::Enter => b.insert_newline(&unit),
            KeyCode::Tab if b.selected_text().is_some_and(|t| t.contains('\n')) => b.indent_lines(&unit),
            KeyCode::Tab => b.insert_str(&unit),
            KeyCode::Left if ctrl || alt => b.word_left(shift),
            KeyCode::Right if ctrl || alt => b.word_right(shift),
            KeyCode::Backspace => b.backspace(),
            KeyCode::Delete => b.delete_forward(),
            KeyCode::Left => b.left(shift),
            KeyCode::Right => b.right(shift),
            KeyCode::Up if !wrap => b.up(shift),
            KeyCode::Down if !wrap => b.down(shift),
            KeyCode::Home => b.home(),
            KeyCode::End => b.end(),
            KeyCode::PageUp if !wrap => (0..page).for_each(|_| b.up(shift)),
            KeyCode::PageDown if !wrap => (0..page).for_each(|_| b.down(shift)),
            _ => return,
        }
        self.follow_cursor();
    }

    /// Run a command. `armed` is true if the user pressed the same key twice (quit, close tab).
    pub(super) fn run(&mut self, cmd: Cmd, armed: bool) {
        if cmd != Cmd::Save {
            self.save_confirm = None;
        }
        if cmd != Cmd::Complete {
            self.cancel_completion();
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
            Cmd::Save => self.save_active(),
            Cmd::Copy | Cmd::Cut => {
                if let Some(text) = self.doc().buf.selected_text() {
                    self.copy = true;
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
                let unit = self.cfg.indent_unit_for(self.docs[self.active].lang_name());
                self.doc().buf.indent_lines(&unit);
            }
            Cmd::Unindent => {
                let lang = self.docs[self.active].lang_name();
                let width = if self.cfg.use_tabs_for(lang) { 1 } else { self.cfg.tab_size_for(lang) };
                self.doc().buf.unindent_lines(width);
            }
            Cmd::CloseTab => self.close_tab(self.active, armed),
            Cmd::NewTab => {
                self.docs.push(Doc::new(Buffer::from_str("")));
                self.select_tab(self.docs.len() - 1);
            }
            Cmd::ToggleSidebar => {
                let from = if self.side_area.width == 0 { 0 }
                    else if self.cfg.sidebar_right { self.body.right() - self.side_area.x + 1 }
                    else { self.side_area.right() + 1 };
                self.slide = Some((std::time::Instant::now(), from));
                self.sidebar = if self.body.width < super::draw::COMPACT { self.focus != Focus::Sidebar } else { !self.sidebar };
                self.focus = if self.sidebar && self.body.width < super::draw::COMPACT { Focus::Sidebar } else { Focus::Editor };
            }
            Cmd::FocusSidebar => {
                self.sidebar = true;
                self.focus = if self.focus == Focus::Editor { Focus::Sidebar } else { Focus::Editor };
            }
            Cmd::FocusFiles => {
                self.source.side = false;
                self.sidebar = true;
                self.focus = Focus::Sidebar;
            }
            Cmd::FocusEditor => self.focus = Focus::Editor,
            Cmd::Top => self.doc().buf.set_cursor_at(0, 0, false),
            Cmd::Bottom => {
                let last = self.doc().buf.line_count() - 1;
                self.doc().buf.set_cursor_at(last, usize::MAX, false);
            }
            Cmd::SidebarWider | Cmd::SidebarNarrower => {
                self.sidebar = true;
                let width = if cmd == Cmd::SidebarWider { self.side_width + 4 } else { self.side_width.saturating_sub(4) };
                self.side_width = super::draw::clamp_sidebar(width, self.body.width);
            }
            Cmd::Tutorial => self.open_tutorial(),
            Cmd::ToggleComment => {
                let marks = self.docs[self.active].lang().and_then(|l| l.comment());
                match marks {
                    Some((open, close)) => self.doc().buf.toggle_comment(open, close),
                    None => self.msg = "This file type has no comments.".into(),
                }
                self.follow_cursor();
            }
            Cmd::MatchBracket => {
                let b = &mut self.doc().buf;
                match b.bracket_pair() {
                    Some((from, to)) => {
                        // From an opening bracket, land after its partner. From a closing one, land before it.
                        b.goto_char(if to > from { to + 1 } else { to });
                        self.follow_cursor();
                    }
                    None => self.msg = "No matching bracket.".into(),
                }
            }
            Cmd::Format => self.format_file(),
            Cmd::Rename => self.start_rename(),
            Cmd::References => self.find_references(),
            Cmd::Actions => self.show_actions(),
            Cmd::Symbols => self.show_symbols(),
            Cmd::Back => self.go_back(),
            Cmd::Forward => self.go_forward(),
            Cmd::Definition => self.lsp_request(Req::Definition),
            Cmd::Hover => self.lsp_request(Req::Hover),
            Cmd::Complete => self.request_completion(zein_lsp::CompletionTrigger::Invoked, true),
            Cmd::NextProblem => self.next_problem(),
            Cmd::Theme => {
                self.cfg.theme = self.cfg.theme.next();
                self.cfg.apply_tint(self.terminal_bg);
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
                let target = self.target.clone().or_else(|| super::targets::all(file.as_deref(), &self.root).into_iter().next());
                match target {
                    Some(t) => self.start_target(t),
                    None => self.msg = "Nothing to run here. Press Shift+F5 to see the targets.".into(),
                }
            }
            Cmd::RunTarget => self.target_menu(),
            Cmd::Read => self.read_markdown(),
            Cmd::Settings => self.overlay = Some(Overlay::Settings(0)),
            Cmd::Keymap => self.edit_keymap(),
            Cmd::Wrap => self.toggle_wrap(),
            Cmd::Blame => self.blame_command(),
            Cmd::NewFile | Cmd::NewFolder => self.ask_new_entry(cmd == Cmd::NewFolder),
            Cmd::GotoLine => self.overlay = Some(Overlay::Goto(String::new())),
            Cmd::Palette => {
                let mut items: Vec<(String, String)> = COMMANDS.iter().map(|&(cmd, name, _)| (name.to_string(), self.key_label(cmd))).collect();
                items.extend(self.plugins.commands().into_iter().map(|n| (n, "plugin".to_string())));
                self.overlay = Some(Overlay::Palette(Picker::new("Command palette", items)));
            }
            Cmd::Files => self.open_picker(),
            Cmd::Changes => self.toggle_changes(),
            Cmd::CommitView | Cmd::Graph => self.open_commit_view(cmd == Cmd::Graph),
        }
        if cmd.is_editor() {
            self.follow_cursor();
        }
    }

    pub(super) fn on_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        self.confirm = false;
        self.save_confirm = None;
        self.cancel_completion();
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let right = self.cfg.sidebar_right;
                let border = if right { self.side_area.x.saturating_sub(1) } else { self.side_area.right() };
                if self.side_area.width > 0 && x == border && y >= self.body.y && y < self.body.bottom() {
                    self.side_drag = true;
                } else if self.sidebar && self.side_area.contains(x, y) {
                    self.focus = Focus::Sidebar;
                    let i = self.side_off + (y - self.side_area.y) as usize;
                    if self.source.side {
                        self.source_side_click((y - self.side_area.y) as usize, x);
                    } else if i < self.tree.len() {
                        self.sel = i;
                        self.activate(i);
                    }
                } else if let Some(i) = self.pane_rects.iter().position(|r| r.contains(x, y)) {
                    if i != self.pane {
                        self.focus_pane(i);
                    }
                    self.focus = Focus::Editor;
                    self.doc().buf.collapse_cursors();
                    self.place_cursor(x, y, false);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) if self.side_drag => {
                self.slide = None;
                self.side_width = super::draw::drag_width(self.body, self.cfg.sidebar_right, x);
            }
            MouseEventKind::Up(MouseButton::Left) => self.side_drag = false,
            MouseEventKind::Drag(MouseButton::Left) if self.focus == Focus::Editor => {
                self.place_cursor(x, y, true);
            }
            _ => {}
        }
    }

    pub(super) fn place_cursor(&mut self, x: u16, y: u16, select: bool) {
        let (a, g) = (self.edit_area, self.gutter);
        let tab = self.cfg.tab_size_for(self.docs[self.active].lang_name());
        let (row, column) = (y.saturating_sub(a.y) as usize, x.saturating_sub(a.x + g) as usize);
        let (line, cell) = if self.cfg.soft_wrap {
            self.wrapped_click(row, column)
        } else {
            let d = &self.docs[self.active];
            ((d.sy + row).min(d.buf.line_count() - 1), d.sx + column)
        };
        let d = self.doc();
        let col = super::width::char_at(&d.buf.line_text(line), cell, tab);
        d.buf.set_cursor_at(line, col, select);
        self.follow_cursor();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn jump_keys_map_to_commands() {
        assert!(key_cmd(&key(KeyCode::Char('1'), KeyModifiers::ALT)) == Some(Cmd::FocusFiles));
        assert!(key_cmd(&key(KeyCode::Char('2'), KeyModifiers::ALT)) == Some(Cmd::FocusEditor));
        assert!(key_cmd(&key(KeyCode::Char('l'), KeyModifiers::CONTROL)) == Some(Cmd::FocusFiles));
        assert!(key_cmd(&key(KeyCode::Char('u'), KeyModifiers::CONTROL)) == Some(Cmd::FocusEditor));
        assert!(key_cmd(&key(KeyCode::Home, KeyModifiers::CONTROL)) == Some(Cmd::Top));
        assert!(key_cmd(&key(KeyCode::End, KeyModifiers::CONTROL)) == Some(Cmd::Bottom));
        assert!(key_cmd(&key(KeyCode::Home, KeyModifiers::ALT)) == Some(Cmd::Top));
        assert!(key_cmd(&key(KeyCode::End, KeyModifiers::ALT)) == Some(Cmd::Bottom));
        assert!(key_cmd(&key(KeyCode::Home, KeyModifiers::NONE)).is_none());
    }

    #[test]
    fn comment_bracket_and_history_keys() {
        let ctrl = KeyModifiers::CONTROL;
        for c in ['/', '_', '7'] {
            assert!(key_cmd(&key(KeyCode::Char(c), ctrl)) == Some(Cmd::ToggleComment), "{c}");
        }
        for c in [']', '5'] {
            assert!(key_cmd(&key(KeyCode::Char(c), ctrl)) == Some(Cmd::MatchBracket), "{c}");
        }
        assert!(key_cmd(&key(KeyCode::Char('o'), ctrl)) == Some(Cmd::Back));
        assert!(key_cmd(&key(KeyCode::Char('O'), ctrl | KeyModifiers::SHIFT)) == Some(Cmd::Forward));
        assert!(key_cmd(&key(KeyCode::Char('o'), ctrl | KeyModifiers::SHIFT)) == Some(Cmd::Forward));
        assert!(key_cmd(&key(KeyCode::Char('/'), KeyModifiers::NONE)).is_none());
    }

    #[test]
    fn every_command_with_a_key_is_listed_once() {
        for cmd in [Cmd::FocusFiles, Cmd::FocusEditor, Cmd::Top, Cmd::Bottom, Cmd::ToggleComment, Cmd::MatchBracket, Cmd::Back, Cmd::Forward] {
            assert_eq!(COMMANDS.iter().filter(|c| c.0 == cmd).count(), 1);
        }
    }
}
