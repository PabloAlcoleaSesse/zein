use super::{App, Focus, config::{self, Config, Kind, SETTINGS, Spec}, git, width};
use super::{keys::COMMANDS, menu::Menu};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError, channel}}};
use zein_core::{fuzzy, search::Hit};
use zein_lsp::CompletionItem;
/// A list that the user filters by typing. Used by the palette and the file finder.
pub(super) struct Picker {
    title: &'static str,
    query: String,
    pub(super) items: Vec<(String, String)>, // label, text at the right side
    hits: Vec<usize>,             // indexes of `items`, best first
    sel: usize,                   // position in `hits`
    loading: Option<FileLoad>,
}

struct FileLoad {
    id: u64,
    accept: bool,
}

impl Picker {
    pub(super) fn new(title: &'static str, items: Vec<(String, String)>) -> Self {
        let mut p = Self { title, query: String::new(), items, hits: vec![], sel: 0, loading: None };
        p.refilter();
        p
    }

    fn refilter(&mut self) {
        let mut v: Vec<(i64, usize)> = (self.items.iter().enumerate())
            .filter_map(|(i, (label, _))| fuzzy::score(&self.query, label).map(|s| (s, i)))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        self.hits = v.into_iter().map(|(_, i)| i).collect();
        self.sel = 0;
    }

    pub(super) fn selected(&self) -> Option<usize> {
        self.hits.get(self.sel).copied()
    }
}

pub(super) struct FindBar {
    query: String,
    with: String,
    replace: bool, // show the replace field
    field: usize,  // 0 = query, 1 = replacement
    found: bool,
    bad: bool, // the query is not a valid regular expression
}

/// Search in all files of the project. The search runs on its own thread.
pub(super) struct SearchBar {
    pub(super) query: String,
    pub(super) ran: String, // the query of the last search
    pub(super) hits: Vec<Hit>,
    pub(super) sel: usize,
    pub(super) rx: Option<Receiver<Hit>>,
    pub(super) cancel: Arc<AtomicBool>,
}

impl SearchBar {
    pub(super) fn running(&self) -> bool {
        self.rx.is_some()
    }

    /// Start a search for `query`. A search that still runs stops.
    pub(super) fn start(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.ran = self.query.clone();
        self.hits.clear();
        self.sel = 0;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let (query, cancel) = (self.query.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let files = git::list_project_files();
            zein_core::search::search(Path::new("."), &files, &query, 500, &cancel, |h| {
                let _ = tx.send(h);
            });
        });
    }

    /// Take the hits that came in. The search is done when the thread ends.
    pub(super) fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(h) => self.hits.push(h),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.rx = None;
    }
}

pub(super) struct Completions {
    all: Vec<CompletionItem>,
    pub(super) hits: Vec<usize>,
    pub(super) sel: usize,
    pub(super) prefix: usize, // chars before the cursor that the choice replaces
    pub(super) doc: u64,
    pub(super) line: usize,
    pub(super) start_col: usize,
    pub(super) incomplete: bool,
    pub(super) manual: bool,
}

impl Completions {
    pub(super) fn new(
        all: Vec<CompletionItem>,
        prefix: &str,
        doc: u64,
        line: usize,
        start_col: usize,
        incomplete: bool,
        manual: bool,
    ) -> Self {
        let mut c = Self { all, hits: vec![], sel: 0, prefix: 0, doc, line, start_col, incomplete, manual };
        c.refilter(prefix);
        c
    }

    pub(super) fn refilter(&mut self, prefix: &str) {
        self.prefix = prefix.chars().count();
        let mut scored: Vec<(i64, usize)> = self
            .all
            .iter()
            .enumerate()
            .filter_map(|(i, item)| fuzzy::score(prefix, &item.filter).map(|s| (s, i)))
            .collect();
        scored.sort_by(|&(sa, ia), &(sb, ib)| {
            sb.cmp(&sa).then_with(|| {
                let (a, b) = (&self.all[ia].sort, &self.all[ib].sort);
                if !a.is_empty() && !b.is_empty() { a.cmp(b) } else { ia.cmp(&ib) }
            })
        });
        self.hits = scored.into_iter().take(12).map(|(_, i)| i).collect();
        self.sel = 0;
    }

    pub(super) fn should_hide(&self, prefix: &str) -> bool {
        self.hits.is_empty()
            || (!self.manual
                && self.hits.len() == 1
                && !prefix.is_empty()
                && self.all[self.hits[0]].insert == prefix)
    }

    pub(super) fn selected(&self) -> Option<&CompletionItem> {
        self.hits.get(self.sel).map(|&i| &self.all[i])
    }

    pub(super) fn item(&self, index: usize) -> &CompletionItem {
        &self.all[index]
    }
}

pub(super) enum Overlay {
    Settings(usize),
    Palette(Picker),
    Menu(Menu),
    Files(Picker),
    Find(FindBar),
    Goto(String),
    Name(super::create::NameBar),
    Search(SearchBar),
    Info(Vec<String>),
    Complete(Completions),
    Recovery,
    Source,
    Targets(Box<super::run_menu::TargetsUi>),
    /// References, symbols and fixes from a language server.
    List(Box<super::lsp_edit::ListUi>),
    /// The new name for a rename.
    Rename(String),
}

impl App {
    pub(super) fn open_picker(&mut self) {
        self.file_picker_id += 1;
        let mut picker = Picker::new("Go to file", vec![]);
        picker.loading = Some(FileLoad { id: self.file_picker_id, accept: false });
        self.git_pending += 1;
        self.git.request(git::Request::Files(self.file_picker_id));
        self.overlay = Some(Overlay::Files(picker));
    }

    pub(super) fn picker_files(&mut self, id: u64, files: Vec<String>) {
        if let Some(Overlay::Files(p)) = &mut self.overlay
            && let Some(load) = &p.loading && load.id == id {
            let accept = load.accept;
            p.loading = None;
            p.items = files.into_iter().map(|f| (f, String::new())).collect();
            p.refilter();
            if accept {
                self.overlay_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            }
        }
    }

    pub(super) fn open_find(&mut self, replace: bool) {
        let b = &self.docs[self.active].buf;
        self.find_from = b.selection().map_or(b.cursor(), |s| s.0);
        let query = b.selected_text().unwrap_or_else(|| self.last_query.clone());
        self.overlay = Some(Overlay::Find(FindBar { query, with: String::new(), replace, field: 0, found: true, bad: false }));
        self.find_jump(self.find_from, true);
    }

    /// Select the next match of the query, starting at `from`.
    fn find_jump(&mut self, from: usize, forward: bool) {
        let Some(Overlay::Find(fb)) = &mut self.overlay else { return };
        let b = &mut self.docs[self.active].buf;
        let hit = if self.find_regex {
            match zein_core::regex(&fb.query) {
                Ok(re) => {
                    fb.bad = false;
                    b.find_regex(&re, from, forward)
                }
                Err(_) => {
                    fb.bad = !fb.query.is_empty();
                    None
                }
            }
        } else {
            fb.bad = false;
            b.find(&fb.query, from, forward)
        };
        if let Some((s, e)) = hit {
            b.select(s, e);
        }
        fb.found = hit.is_some() || fb.query.is_empty();
        self.follow_cursor();
    }

    pub(super) fn toggle_regex(&mut self) {
        self.find_regex = !self.find_regex;
        self.msg = format!("Regular expressions in find: {}.", if self.find_regex { "on" } else { "off" });
    }

    /// Replace the selection if it matches the query. It returns false if it does not.
    fn replace_selected(&mut self, fb: &FindBar) -> bool {
        let b = &mut self.docs[self.active].buf;
        if self.find_regex {
            zein_core::regex(&fb.query).is_ok_and(|re| b.replace_match_regex(&re, &fb.with))
        } else {
            b.replace_match(&fb.query, &fb.with)
        }
    }

    fn replace_everywhere(&mut self, fb: &FindBar) -> Option<usize> {
        let b = &mut self.docs[self.active].buf;
        if self.find_regex {
            zein_core::regex(&fb.query).ok().map(|re| b.replace_all_regex(&re, &fb.with))
        } else {
            Some(b.replace_all(&fb.query, &fb.with))
        }
    }

    fn find_step(&mut self, forward: bool) {
        let b = &self.docs[self.active].buf;
        let from = match b.selection() {
            Some((s, e)) => if forward { e } else { s },
            None => b.cursor(),
        };
        self.find_jump(from, forward);
    }

    /// The rows of the Settings dialog: the settings of the registry, then a row that opens the config file.
    fn settings_rows(&self) -> Vec<[String; 2]> {
        let mut rows: Vec<[String; 2]> = SETTINGS.iter().map(|spec| {
            [spec.label.to_string(), setting_text(spec, &self.cfg.get(spec.key).unwrap_or_default())]
        }).collect();
        rows.push(["Edit config.toml".into(), "Open ›".into()]);
        rows
    }

    pub(super) fn settings_key(&mut self, mut selected: usize, code: KeyCode) {
        let last = SETTINGS.len();
        match code {
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => selected = (selected + 1).min(last),
            KeyCode::PageUp => selected = selected.saturating_sub(8),
            KeyCode::PageDown => selected = (selected + 8).min(last),
            KeyCode::Home => selected = 0,
            KeyCode::End => selected = last,
            KeyCode::Left if selected < last => self.change_setting(&SETTINGS[selected], false),
            KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') if selected < last => self.change_setting(&SETTINGS[selected], true),
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => {
                let Some(path) = Config::path() else {
                    self.msg = "Cannot find the settings folder.".into();
                    return;
                };
                if let Some(dir) = path.parent() && let Err(e) = std::fs::create_dir_all(dir) {
                    self.msg = format!("Cannot open the settings folder. {e}");
                    return;
                }
                self.open_file(path);
                self.focus = Focus::Editor;
                return;
            }
            _ => {}
        }
        self.overlay = Some(Overlay::Settings(selected));
    }

    /// Step a setting to its next (or previous) value, use it at once and write it to the config file.
    fn change_setting(&mut self, spec: &Spec, forward: bool) {
        let value = self.cfg.next_value(spec, forward);
        if let Err(e) = self.cfg.set(spec.key, &value) {
            self.msg = e;
            return;
        }
        match spec.key {
            "theme" => self.cfg.theme = self.cfg.theme.clone().tinted(self.terminal_bg),
            "sidebar" => self.sidebar = self.cfg.sidebar,
            "sidebar_width" => self.side_width = self.cfg.sidebar_width,
            "show_hidden" => {
                let show = self.tree.get(self.sel).map(|n| n.path.clone()).unwrap_or_else(|| self.root.clone());
                self.reload_tree(&show);
            }
            _ => {}
        }
        if let Some(path) = &self.config_file && let Err(e) = config::persist_to(path, spec.key, &value) {
            self.msg = format!("Changed, but it is not saved: {e}");
        }
    }

    pub(super) fn overlay_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        if matches!(self.overlay, Some(Overlay::Recovery)) {
            match k.code {
                KeyCode::Enter => self.choose_recovery(true),
                KeyCode::Delete => self.choose_recovery(false),
                KeyCode::Esc => self.recoveries.clear(),
                _ => return,
            }
            self.overlay = None;
            return;
        }
        if matches!(self.overlay, Some(Overlay::Source)) {
            return self.source_key(k);
        }
        if matches!(self.overlay, Some(Overlay::Targets(_))) {
            return self.targets_key(k);
        }
        if ctrl && k.code == KeyCode::Char('v') && matches!(self.overlay, Some(Overlay::Find(_))) {
            return self.paste(&self.clip.clone());
        }
        if k.code == KeyCode::Esc {
            match &self.overlay {
                Some(Overlay::Find(fb)) => self.last_query = fb.query.clone(),
                Some(Overlay::Search(sb)) => sb.cancel.store(true, Ordering::Relaxed),
                Some(Overlay::Complete(_)) => self.cancel_completion(),
                _ => {}
            }
            self.overlay = None;
            return;
        }
        match self.overlay.take() {
            Some(Overlay::Settings(selected)) => self.settings_key(selected, k.code),
            Some(Overlay::Palette(mut p)) => {
                if k.code == KeyCode::Enter {
                    match p.selected() {
                        Some(i) if i < COMMANDS.len() => self.run(COMMANDS[i].0, false),
                        Some(i) => self.run_plugin(&p.items[i].0),
                        None => {}
                    }
                } else {
                    edit_picker(&mut p, &k);
                    self.overlay = Some(Overlay::Palette(p));
                }
            }
            Some(Overlay::Menu(mut m)) => match k.code {
                KeyCode::Enter if m.sel < m.rows.len() => {
                    let act = m.rows.swap_remove(m.sel).1;
                    self.menu_act(act);
                }
                KeyCode::Up | KeyCode::Down => {
                    m.sel = if k.code == KeyCode::Up { m.sel.saturating_sub(1) } else { (m.sel + 1).min(m.rows.len() - 1) };
                    self.overlay = Some(Overlay::Menu(m));
                }
                _ => self.overlay = Some(Overlay::Menu(m)),
            },
            Some(Overlay::Files(mut p)) => {
                if k.code == KeyCode::Enter {
                    if let Some(load) = &mut p.loading {
                        load.accept = true;
                        self.overlay = Some(Overlay::Files(p));
                    } else if let Some(i) = p.selected() {
                        self.remember();
                        self.open_file(PathBuf::from(&p.items[i].0));
                    }
                } else {
                    edit_picker(&mut p, &k);
                    self.overlay = Some(Overlay::Files(p));
                }
            }
            Some(Overlay::Search(mut sb)) => {
                match k.code {
                    KeyCode::Enter if sb.query != sb.ran => sb.start(),
                    KeyCode::Enter => {
                        if let Some(h) = sb.hits.get(sb.sel) {
                            sb.cancel.store(true, Ordering::Relaxed);
                            let (path, line, col, len) = (PathBuf::from(&h.path), h.line, h.col, sb.ran.chars().count());
                            self.remember();
                            self.open_file(path);
                            let b = &mut self.doc().buf;
                            b.set_cursor_at(line, col, false);
                            let at = b.cursor();
                            b.select(at, at + len);
                            self.follow_cursor();
                            return;
                        }
                    }
                    KeyCode::Up => sb.sel = sb.sel.saturating_sub(1),
                    KeyCode::Down => sb.sel = (sb.sel + 1).min(sb.hits.len().saturating_sub(1)),
                    KeyCode::Backspace => {
                        sb.query.pop();
                    }
                    KeyCode::Char(c) if !ctrl && !alt => sb.query.push(c),
                    _ => {}
                }
                self.overlay = Some(Overlay::Search(sb));
            }
            Some(Overlay::Info(_) | Overlay::Source) => {}
            Some(Overlay::Complete(mut c)) => match k.code {
                KeyCode::Up if !ctrl && !alt && !shift => {
                    c.sel = c.sel.saturating_sub(1);
                    self.overlay = Some(Overlay::Complete(c));
                }
                KeyCode::Down if !ctrl && !alt && !shift => {
                    c.sel = (c.sel + 1).min(c.hits.len().saturating_sub(1));
                    self.overlay = Some(Overlay::Complete(c));
                }
                KeyCode::Enter | KeyCode::Tab if !ctrl && !alt && !shift => {
                    self.cancel_completion();
                    if let Some(insert) = c.selected().map(|item| item.insert.clone()) {
                        let b = &mut self.doc().buf;
                        let at = b.cursor();
                        b.select(at - c.prefix.min(at), at);
                        b.paste(&insert);
                        self.follow_cursor();
                    }
                }
                KeyCode::Char(ch) if !ctrl && !alt && super::is_ident(ch) => {
                    self.type_editor_char(ch);
                    self.update_completion(c);
                }
                KeyCode::Backspace if !ctrl && !alt => {
                    self.doc().buf.backspace();
                    self.follow_cursor();
                    self.update_completion(c);
                }
                _ => {
                    self.cancel_completion();
                    self.on_key(k); // any other key closes the list and does its own work
                }
            },
            Some(Overlay::Name(mut bar)) => match k.code {
                KeyCode::Enter => self.create_entry(bar),
                KeyCode::Backspace => {
                    bar.text.pop();
                    self.overlay = Some(Overlay::Name(bar));
                }
                KeyCode::Char(c) if !ctrl && !alt => {
                    bar.text.push(c);
                    self.overlay = Some(Overlay::Name(bar));
                }
                _ => self.overlay = Some(Overlay::Name(bar)),
            },
            Some(Overlay::List(mut l)) => {
                if k.code == KeyCode::Enter {
                    self.choose_entry(*l);
                } else {
                    edit_picker(&mut l.picker, &k);
                    self.overlay = Some(Overlay::List(l));
                }
            }
            Some(Overlay::Rename(mut name)) => match k.code {
                KeyCode::Enter => self.rename_to(name),
                KeyCode::Backspace => {
                    name.pop();
                    self.overlay = Some(Overlay::Rename(name));
                }
                KeyCode::Char(c) if !ctrl && !alt => {
                    name.push(c);
                    self.overlay = Some(Overlay::Rename(name));
                }
                _ => self.overlay = Some(Overlay::Rename(name)),
            },
            Some(Overlay::Goto(mut n)) => match k.code {
                KeyCode::Enter => {
                    let line = n.parse::<usize>().unwrap_or(1).max(1) - 1;
                    self.remember();
                    self.doc().buf.set_cursor_at(line, 0, false);
                    self.follow_cursor();
                }
                KeyCode::Backspace => {
                    n.pop();
                    self.overlay = Some(Overlay::Goto(n));
                }
                KeyCode::Char(c) if c.is_ascii_digit() && n.len() < 9 => {
                    n.push(c);
                    self.overlay = Some(Overlay::Goto(n));
                }
                _ => self.overlay = Some(Overlay::Goto(n)),
            },
            Some(Overlay::Find(mut fb)) => {
                let text = if fb.field == 0 { &mut fb.query } else { &mut fb.with };
                let mut changed = false;
                let mut action = None; // Some(true) = next, Some(false) = previous
                match k.code {
                    KeyCode::Char(c) if !ctrl && !alt => {
                        text.push(c);
                        changed = fb.field == 0;
                    }
                    KeyCode::Backspace => {
                        text.pop();
                        changed = fb.field == 0;
                    }
                    KeyCode::Tab if fb.replace => fb.field = 1 - fb.field,
                    KeyCode::Up => action = Some(false),
                    KeyCode::Down => action = Some(true),
                    KeyCode::Char('r') if alt && !ctrl => {
                        self.toggle_regex();
                        self.overlay = Some(Overlay::Find(fb));
                        self.find_jump(self.find_from, true);
                        return;
                    }
                    KeyCode::Enter if alt && fb.replace => {
                        self.msg = match self.replace_everywhere(&fb) {
                            Some(n) => format!("Replaced {n}."),
                            None => "The pattern is not valid.".into(),
                        };
                        self.last_query = fb.query;
                        self.follow_cursor();
                        return;
                    }
                    KeyCode::Enter if fb.field == 1 => {
                        self.replace_selected(&fb);
                        action = Some(true);
                    }
                    KeyCode::Enter => action = Some(true),
                    _ => {}
                }
                self.overlay = Some(Overlay::Find(fb));
                if changed {
                    self.find_jump(self.find_from, true);
                } else if let Some(forward) = action {
                    self.find_step(forward);
                }
            }
            Some(Overlay::Recovery | Overlay::Targets(_)) | None => {}
        }
    }

    pub(super) fn paste(&mut self, text: &str) {
        self.save_confirm = None;
        if self.source_paste(text) {
            return;
        }
        let line = text.lines().next().unwrap_or("");
        if let Some(start) = &mut self.start && self.overlay.is_none() {
            start.query.push_str(line);
            start.sel = 0;
            return;
        }
        match &mut self.overlay {
            Some(Overlay::Palette(p) | Overlay::Files(p)) => {
                p.query.push_str(line);
                p.refilter();
                return;
            }
            Some(Overlay::List(l)) => {
                l.picker.query.push_str(line);
                l.picker.refilter();
                return;
            }
            Some(Overlay::Rename(name)) => {
                name.push_str(line);
                return;
            }
            Some(Overlay::Find(fb)) => {
                if fb.field == 0 {
                    fb.query.push_str(text);
                    self.find_jump(self.find_from, true);
                } else {
                    fb.with.push_str(text);
                }
                return;
            }
            Some(Overlay::Search(sb)) => {
                sb.query.push_str(line);
                return;
            }
            Some(Overlay::Name(bar)) => {
                bar.text.push_str(line);
                return;
            }
            Some(Overlay::Complete(_)) => {
                self.overlay = None;
                self.cancel_completion();
            }
            Some(Overlay::Settings(_) | Overlay::Menu(_) | Overlay::Info(_) | Overlay::Recovery | Overlay::Source) => return,
            Some(Overlay::Targets(ui)) => {
                if let Some(text) = ui.edit.as_mut().and_then(|e| e.input.as_mut()) {
                    text.push_str(line);
                }
                return;
            }
            Some(Overlay::Goto(_)) => return,
            None => {}
        }
        if self.focus == Focus::Editor && !text.is_empty() {
            self.doc().buf.paste(text);
            self.follow_cursor();
        }
    }

    pub(super) fn choose_row(&mut self, row: usize, accept: bool) {
        let settings_count = SETTINGS.len() + 1;
        if let Some(overlay) = &mut self.overlay {
            match overlay {
                Overlay::Settings(selected) if row < settings_count => *selected = row,
                Overlay::Palette(p) | Overlay::Files(p) if row < p.hits.len() => p.sel = row,
                Overlay::List(l) if row < l.picker.hits.len() => l.picker.sel = row,
                Overlay::Menu(m) if row < m.rows.len() => m.sel = row,
                Overlay::Search(s) if row < s.hits.len() => s.sel = row,
                Overlay::Complete(c) if row < c.hits.len() => c.sel = row,
                Overlay::Targets(ui) => ui.select(row),
                _ => return,
            }
        } else if let Some(start) = &mut self.start {
            start.sel = row;
        } else {
            return;
        }
        if accept { self.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)); }
    }

    pub(super) fn dialog(&self, width: u16, height: u16) -> Value {
        let visible = |s: &str| s.replace('\r', "␍").replace('\n', "↵").replace('\t', "⇥");
        match &self.overlay {
            Some(Overlay::Settings(selected)) => {
                let shown = height.saturating_sub(9).max(1) as usize;
                let offset = (selected + 1).saturating_sub(shown);
                let rows: Vec<_> = self.settings_rows().into_iter().skip(offset).take(shown).collect();
                let (group, help) = SETTINGS.get(*selected).map_or(("Config file", "Open the file to set more: [colors], [language.x], [lsp.x]."), |spec| (spec.group, spec.help));
                json!({"kind":"settings","title":"Settings","sub":format!("{group}   ←→ Change   Esc Close"),"hint":help,
                       "rows":rows,"selected":selected,"offset":offset})
            }
            Some(Overlay::Recovery) => {
                let name = self.recoveries.front().and_then(|entry| entry.path.as_deref())
                    .map_or_else(|| "untitled".into(), |path| path.display().to_string());
                json!({"kind":"info", "title":"Recover unsaved text", "lines":[name,"Enter  Recover    Delete  Discard    Esc  Keep for later"]})
            }
            Some(Overlay::Menu(m)) => {
                let shown = height.saturating_sub(4).max(1) as usize;
                let offset = (m.sel + 1).saturating_sub(shown);
                let rows: Vec<_> = (offset..m.rows.len().min(offset + shown)).map(|i| [m.rows[i].0.clone(), m.command(i).map_or(String::new(), |c| self.key_label(c))]).collect();
                let (x, y) = m.at.map_or((-1, -1), |(x, y)| (i32::from(x), i32::from(y)));
                json!({"kind":"menu","rows":rows,"selected":m.sel,"offset":offset,"x":x,"y":y})
            }
            Some(Overlay::Source) => self.source_dialog(width, height),
            Some(Overlay::Targets(ui)) => ui.dialog(height),
            Some(Overlay::Palette(p) | Overlay::Files(p)) => picker_json(p, height),
            Some(Overlay::List(l)) => picker_json(&l.picker, height),
            Some(Overlay::Rename(name)) => json!({"kind":"prompt","title":"Rename to","query":name,"hint":"Enter Rename   Esc Cancel"}),
            Some(Overlay::Search(s)) => {
                let shown = height.saturating_sub(7).clamp(1, 18) as usize;
                let offset = (s.sel + 1).saturating_sub(shown);
                let rows: Vec<_> = s.hits.iter().skip(offset).take(shown).map(|h| {
                    [format!("{}:{}  {}",h.path,h.line+1,width::crop(&h.text,width as usize)),String::new()]
                }).collect();
                let hint = if s.running() { format!("Searching… {} found",s.hits.len()) }
                    else if s.query != s.ran { "Press Enter to search".into() }
                    else if rows.is_empty() { "no match".into() }
                    else { format!("{} found",s.hits.len()) };
                json!({"kind":"picker","title":"Search in project","query":s.query,"rows":rows,
                       "offset":offset,"selected":s.sel,"count":s.hits.len(),"hint":hint,"busy":s.running()})
            }
            Some(Overlay::Find(f)) => {
                let hint = if f.bad { "The pattern is not valid" }
                    else if !f.found { "No match" }
                    else if f.replace { "Tab field   Enter replace   Alt+Enter all   Alt+R regex" }
                    else { "↑↓ matches   Alt+R regex   Esc close" };
                json!({"kind":"bar","title":if self.find_regex {"Find [regex]"} else {"Find"},"query":visible(&f.query),
                       "replace":f.replace,"with":visible(&f.with),"field":f.field,"hint":hint,"bad":f.bad || !f.found})
            }
            Some(Overlay::Info(lines)) => json!({"kind":"info","title":"Info   Esc closes","lines":lines.iter().take(height as usize).collect::<Vec<_>>()}),
            Some(Overlay::Complete(c)) => {
                let shown = height.saturating_sub(2).clamp(1, 12) as usize;
                let offset = (c.sel + 1).saturating_sub(shown);
                let rows: Vec<_> = c
                    .hits
                    .iter()
                    .skip(offset)
                    .take(shown)
                    .map(|&i| {
                        let item = c.item(i);
                        [&item.label, &item.detail]
                    })
                    .collect();
                json!({"kind":"complete","rows":rows,"selected":c.sel,"offset":offset})
            }
            Some(Overlay::Name(nb)) => {
                let what = if nb.folder { "New folder" } else { "New file" };
                let place = nb.dir.strip_prefix(&self.root).ok().filter(|p| !p.as_os_str().is_empty()).map_or(String::new(), |p| format!(" in {}", p.display()));
                json!({"kind":"prompt","title":format!("{what}{place}"),"query":nb.text,"hint":"Enter Create   Esc Cancel"})
            }
            Some(Overlay::Goto(n)) => json!({"kind":"bar","title":format!("Go to line (1-{})",self.docs[self.active].buf.line_count()),"query":n}),
            None => Value::Null,
        }
    }
}

/// Handle a key that moves or edits the query of a picker.
fn edit_picker(p: &mut Picker, k: &KeyEvent) {
    let plain = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match k.code {
        KeyCode::Up => p.sel = p.sel.saturating_sub(1),
        KeyCode::Down => p.sel = (p.sel + 1).min(p.hits.len().saturating_sub(1)),
        KeyCode::Backspace => {
            p.query.pop();
            p.refilter();
        }
        KeyCode::Char(c) if plain => {
            p.query.push(c);
            p.refilter();
        }
        _ => {}
    }
}

/// How the Settings dialog shows the value of a setting.
fn setting_text(spec: &Spec, literal: &str) -> String {
    match (&spec.kind, literal) {
        (Kind::Bool, "true") => "On".into(),
        (Kind::Bool, _) => "Off".into(),
        (Kind::Number { .. }, "0") if spec.key == "autosave_delay" => "Off".into(),
        (Kind::Number { .. }, n) => n.to_string(),
        (Kind::Choice(_), text) => text.trim_matches('"').to_string(),
    }
}

fn picker_json(p: &Picker, height: u16) -> Value {
    let shown = height.saturating_sub(7).clamp(1, 12) as usize;
    let offset = (p.sel + 1).saturating_sub(shown);
    let rows: Vec<_> = p.hits.iter().skip(offset).take(shown).map(|&i| &p.items[i]).collect();
    json!({"kind":"picker","title":p.title,"query":p.query,"rows":rows,"offset":offset,
           "selected":p.sel,"count":p.hits.len(),"busy":p.loading.is_some()})
}
