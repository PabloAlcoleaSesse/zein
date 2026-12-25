use super::{App, Focus, git, icons, width};
use super::keys::COMMANDS;
use ratatui::{Frame, crossterm::event::{KeyCode, KeyEvent, KeyModifiers}, layout::Rect, style::{Modifier, Style}, text::{Line, Span}, widgets::{Block, BorderType, Clear, Paragraph}};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError, channel}}};
use zein_core::{fuzzy, search::Hit};
use zein_lsp::CompletionItem;
use unicode_width::UnicodeWidthStr;

/// A popup frame: rounded, with a small title.
fn popup_block<'a>(t: &super::config::Theme, title: impl Into<String>) -> Block<'a> {
    let title = title.into();
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(t.gutter)).style(Style::new().bg(t.popup_bg));
    if title.trim().is_empty() {
        return block;
    }
    block.title(Span::styled(format!(" {} ", title.trim()), Style::new().fg(t.accent).add_modifier(Modifier::BOLD)))
}

/// A list that the user filters by typing. Used by the palette and the file finder.
pub(super) struct Picker {
    title: &'static str,
    query: String,
    items: Vec<(String, String)>, // label, text at the right side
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

    fn selected(&self) -> Option<usize> {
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
    pub(super) items: Vec<CompletionItem>,
    pub(super) sel: usize,
    pub(super) prefix: usize, // chars before the cursor that the choice replaces
}

pub(super) enum Overlay {
    Palette(Picker),
    Targets(Picker, Vec<icons::RunTarget>),
    Files(Picker),
    Find(FindBar),
    Goto(String),
    Name(super::create::NameBar),
    Search(SearchBar),
    Info(Vec<String>),
    Complete(Completions),
    Recovery,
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

    pub(super) fn overlay_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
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
        if ctrl && k.code == KeyCode::Char('v') && matches!(self.overlay, Some(Overlay::Find(_))) {
            return self.paste(&self.clip.clone());
        }
        if k.code == KeyCode::Esc {
            match &self.overlay {
                Some(Overlay::Find(fb)) => self.last_query = fb.query.clone(),
                Some(Overlay::Search(sb)) => sb.cancel.store(true, Ordering::Relaxed),
                _ => {}
            }
            self.overlay = None;
            return;
        }
        match self.overlay.take() {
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
            Some(Overlay::Targets(mut p, list)) => {
                if k.code == KeyCode::Enter {
                    if let Some(i) = p.selected() {
                        self.target = Some(list[i].clone());
                        self.msg = format!("Run target: {}", list[i].label);
                    }
                } else {
                    edit_picker(&mut p, &k);
                    self.overlay = Some(Overlay::Targets(p, list));
                }
            }
            Some(Overlay::Files(mut p)) => {
                if k.code == KeyCode::Enter {
                    if let Some(load) = &mut p.loading {
                        load.accept = true;
                        self.overlay = Some(Overlay::Files(p));
                    } else if let Some(i) = p.selected() {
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
            Some(Overlay::Info(_)) => {}
            Some(Overlay::Complete(mut c)) => match k.code {
                KeyCode::Up => {
                    c.sel = c.sel.saturating_sub(1);
                    self.overlay = Some(Overlay::Complete(c));
                }
                KeyCode::Down => {
                    c.sel = (c.sel + 1).min(c.items.len() - 1);
                    self.overlay = Some(Overlay::Complete(c));
                }
                KeyCode::Enter | KeyCode::Tab => {
                    let b = &mut self.doc().buf;
                    let at = b.cursor();
                    b.select(at - c.prefix.min(at), at);
                    b.paste(&c.items[c.sel].insert);
                    self.follow_cursor();
                }
                _ => self.on_key(k), // any other key closes the list and does its own work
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
            Some(Overlay::Goto(mut n)) => match k.code {
                KeyCode::Enter => {
                    let line = n.parse::<usize>().unwrap_or(1).max(1) - 1;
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
            Some(Overlay::Recovery) | None => {}
        }
    }

    pub(super) fn paste(&mut self, text: &str) {
        self.save_confirm = None;
        let line = text.lines().next().unwrap_or("");
        if let Some(start) = &mut self.start && self.overlay.is_none() {
            start.query.push_str(line);
            start.sel = 0;
            return;
        }
        match &mut self.overlay {
            Some(Overlay::Palette(p) | Overlay::Files(p) | Overlay::Targets(p, _)) => {
                p.query.push_str(line);
                p.refilter();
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
            Some(Overlay::Info(_) | Overlay::Complete(_) | Overlay::Recovery) => return,
            Some(Overlay::Goto(_)) => return,
            None => {}
        }
        if self.focus == Focus::Editor && !text.is_empty() {
            self.doc().buf.paste(text);
            self.follow_cursor();
        }
    }

    pub(super) fn draw_overlay(&self, f: &mut Frame, edit: Rect) {
        let t = &self.cfg.theme;
        let bar = Style::new().bg(t.bar_bg);
        let dim = Style::new().fg(t.gutter);
        match &self.overlay {
            Some(Overlay::Recovery) => {
                let area = f.area();
                let w = area.width.min(72);
                let rect = Rect::new(area.x + (area.width - w) / 2, area.y, w, area.height.min(5));
                let block = popup_block(t, " Recover unsaved text ");
                let name = self.recoveries.front().and_then(|entry| entry.path.as_deref())
                    .map_or_else(|| "untitled".into(), |path| path.display().to_string());
                f.render_widget(Clear, rect);
                let lines = vec![Line::raw(name), Line::raw("Enter: recover  Delete: discard  Esc: keep for later")];
                f.render_widget(Paragraph::new(lines).block(block), rect);
            }
            Some(Overlay::Palette(p) | Overlay::Files(p) | Overlay::Targets(p, _)) => {
                let area = f.area();
                let w = area.width.min(90);
                let h = area.height.saturating_sub(4).clamp(3, 18);
                let rect = Rect::new(area.x + (area.width - w) / 2, area.y + 1, w, h.min(area.height));
                f.render_widget(Clear, rect);
                let block = popup_block(t, format!(" {} ", p.title));
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                if inner.height == 0 {
                    return;
                }
                let shown = (inner.height as usize).saturating_sub(1);
                let off = p.sel.saturating_sub(shown.saturating_sub(1));
                let mut lines = vec![Line::from(vec![Span::styled("> ", dim), Span::raw(p.query.as_str())])];
                if p.loading.is_some() {
                    lines.push(Line::styled("Loading files...", dim));
                } else if p.hits.is_empty() {
                    lines.push(Line::styled("No match", dim));
                }
                for (row, &i) in p.hits.iter().enumerate().skip(off).take(shown) {
                    let (label, right) = &p.items[i];
                    let room = (inner.width as usize).saturating_sub(right.width() + 2);
                    let name = width::crop(label, room);
                    let pad = (inner.width as usize).saturating_sub(name.width() + right.width() + 1);
                    let style = if row == p.sel { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
                    lines.push(Line::styled(format!(" {name}{}{right}", " ".repeat(pad)), style));
                }
                f.render_widget(Paragraph::new(lines), inner);
                f.set_cursor_position((cursor_x(inner, 2, &p.query), inner.y));
            }
            Some(Overlay::Find(fb)) => {
                let rows = if fb.replace { 2 } else { 1 };
                let rect = Rect::new(edit.x, (edit.y + edit.height).saturating_sub(rows), edit.width, rows.min(edit.height));
                f.render_widget(Clear, rect);
                let hint = if fb.bad {
                    "The pattern is not valid"
                } else if !fb.found {
                    "No match"
                } else if fb.replace {
                    "Enter: next or replace  Tab: field  Alt+Enter: replace all  Alt+R: regex  Esc: close"
                } else {
                    "Enter or Down: next  Up: previous  Alt+R: regex  Esc: close"
                };
                let hint = if self.find_regex { format!("[regex] {hint}") } else { hint.to_string() };
                let query = fb.query.replace('\r', "␍").replace('\n', "↵").replace('\t', "⇥");
                let with = fb.with.replace('\r', "␍").replace('\n', "↵").replace('\t', "⇥");
                let mut lines = vec![Line::from(vec![
                    Span::styled(" Find: ", dim),
                    Span::raw(query.as_str()),
                    Span::styled(format!("   {hint}"), if fb.found { dim } else { Style::new().fg(t.error) }),
                ])];
                if fb.replace {
                    lines.push(Line::from(vec![Span::styled(" With: ", dim), Span::raw(with.as_str())]));
                }
                f.render_widget(Paragraph::new(lines).style(bar), rect);
                let (row, text) = if fb.field == 0 { (0, &query) } else { (1, &with) };
                f.set_cursor_position((cursor_x(rect, 7, text), rect.y + row));
            }
            Some(Overlay::Search(sb)) => {
                let area = f.area();
                let w = area.width.min(110);
                let h = area.height.saturating_sub(4).clamp(4, 24);
                let rect = Rect::new(area.x + (area.width - w) / 2, area.y + 1, w, h.min(area.height));
                f.render_widget(Clear, rect);
                let block = popup_block(t, " Search in project ");
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                if inner.height < 2 {
                    return;
                }
                let info = if sb.running() {
                    format!("searching... {} found", sb.hits.len())
                } else if sb.query != sb.ran {
                    "press Enter to search".to_string()
                } else if sb.hits.is_empty() {
                    "no match".to_string()
                } else {
                    format!("{} found. Enter opens the match", sb.hits.len())
                };
                let mut lines = vec![
                    Line::from(vec![Span::styled("> ", dim), Span::raw(sb.query.as_str())]),
                    Line::styled(info, dim),
                ];
                let shown = (inner.height as usize).saturating_sub(2);
                let off = sb.sel.saturating_sub(shown.saturating_sub(1));
                for (row, h) in sb.hits.iter().enumerate().skip(off).take(shown) {
                    let style = if row == sb.sel { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
                    let text = format!(" {}:{}  {}", h.path, h.line + 1, h.text);
                    lines.push(Line::styled(width::crop(&text, inner.width as usize).to_string(), style));
                }
                f.render_widget(Paragraph::new(lines), inner);
                f.set_cursor_position((cursor_x(inner, 2, &sb.query), inner.y));
            }
            Some(Overlay::Info(lines)) => {
                let area = f.area();
                let w = area.width.saturating_sub(4).clamp(10, 100);
                let h = (lines.len() as u16 + 2).min(area.height.saturating_sub(2)).max(3);
                let rect = Rect::new(area.x + (area.width.saturating_sub(w)) / 2, (area.y + area.height).saturating_sub(h + 1), w, h);
                f.render_widget(Clear, rect);
                let block = popup_block(t, " Info (Esc closes) ");
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                let text: Vec<Line> = lines.iter().take(inner.height as usize).map(|l| Line::raw(width::crop(l, inner.width as usize))).collect();
                f.render_widget(Paragraph::new(text), inner);
            }
            Some(Overlay::Complete(c)) => {
                let d = &self.docs[self.active];
                let (l, col) = d.buf.line_col();
                let col = width::cell_at(&d.buf.line_text(l), col, self.cfg.tab_size);
                let x = self.edit_area.x.saturating_add(self.gutter).saturating_add(col.saturating_sub(d.sx).min(u16::MAX as usize) as u16);
                let y = self.edit_area.y + l.saturating_sub(d.sy) as u16 + 1;
                let area = f.area();
                let w = (c.items.iter().map(|i| i.label.width() + i.detail.width() + 5).max().unwrap_or(12).clamp(14, 60) as u16).min(area.width);
                let h = (c.items.len() as u16 + 2).min(area.height);
                let x = x.min((area.x + area.width).saturating_sub(w));
                let y = if y + h > area.y + area.height { y.saturating_sub(h + 1) } else { y };
                let rect = Rect::new(x, y, w, h);
                f.render_widget(Clear, rect);
                let block = popup_block(t, String::new());
                let inner = block.inner(rect);
                f.render_widget(block, rect);
                let lines: Vec<Line> = c
                    .items
                    .iter()
                    .enumerate()
                    .take(inner.height as usize)
                    .map(|(i, it)| {
                        let label = width::crop(&it.label, (inner.width as usize).saturating_sub(1));
                        let room = (inner.width as usize).saturating_sub(label.width() + 2);
                        let detail = width::crop(&it.detail, room);
                        let pad = (inner.width as usize).saturating_sub(label.width() + detail.width() + 1);
                        let style = if i == c.sel { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
                        Line::styled(format!(" {label}{}{detail}", " ".repeat(pad)), style)
                    })
                    .collect();
                f.render_widget(Paragraph::new(lines), inner);
            }
            Some(Overlay::Name(nb)) => {
                let rect = Rect::new(edit.x, (edit.y + edit.height).saturating_sub(1), edit.width, 1.min(edit.height));
                f.render_widget(Clear, rect);
                let what = if nb.folder { "New folder" } else { "New file" };
                let place = nb.dir.strip_prefix(&self.root).ok().filter(|p| !p.as_os_str().is_empty()).map_or(String::new(), |p| format!(" in {}", p.display()));
                let prefix = format!(" {what}{place}: ");
                f.render_widget(Paragraph::new(Line::from(vec![Span::styled(prefix.clone(), dim), Span::raw(nb.text.as_str())])).style(bar), rect);
                f.set_cursor_position((cursor_x(rect, prefix.width(), &nb.text), rect.y));
            }
            Some(Overlay::Goto(n)) => {
                let rect = Rect::new(edit.x, (edit.y + edit.height).saturating_sub(1), edit.width, 1.min(edit.height));
                f.render_widget(Clear, rect);
                let total = self.docs[self.active].buf.line_count();
                let line = Line::from(vec![
                    Span::styled(format!(" Go to line (1-{total}): "), dim),
                    Span::raw(n.as_str()),
                ]);
                f.render_widget(Paragraph::new(line).style(bar), rect);
                let x = rect.x + format!(" Go to line (1-{total}): ").chars().count() as u16 + n.len() as u16;
                f.set_cursor_position((x, rect.y));
            }
            None => {}
        }
    }
}

fn cursor_x(rect: Rect, prefix: usize, text: &str) -> u16 {
    rect.x + (prefix + text.width()).min(rect.width.saturating_sub(1) as usize) as u16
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
