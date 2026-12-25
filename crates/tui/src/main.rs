mod config;
mod create;
mod icons;
mod probe;
mod disk;
mod draw;
mod git;
mod highlight;
mod keys;
mod lsp;
mod overlay;
mod recent;
mod recovery;
mod session;
mod start;
mod width;

use config::Config;
use overlay::{Completions, Overlay};
use zein_core::{Buffer, fuzzy};
use zein_lsp::{CompletionItem, Event as LspEvent, SyncKind};
use zein_syntax::{Lang, lang_for_path};
use ratatui::{
    DefaultTerminal,
    backend::CrosstermBackend,
    crossterm::{
        execute,
        terminal::{Clear, ClearType},
        event::{
            self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture,
            Event, KeyboardEnhancementFlags, MouseEventKind, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
        },
    },
    layout::Rect,
};
use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static NEXT_DOC: AtomicU64 = AtomicU64::new(1);

struct Doc {
    id: u64,
    buf: Buffer,
    saving: bool,
    checking: bool,
    recovery_source: Option<PathBuf>,
    backup_version: Option<u64>,
    backing_up: bool,
    sx: usize, // first visible column
    sy: usize, // first visible line
    hl: Option<highlight::Lines>,
    hl_sent: Option<u64>, // text version that we sent to the worker
    hl_done: Option<u64>, // text version of `hl`
    marks: HashMap<usize, git::Mark>,
    git_stale: bool, // the marks need a refresh
    git_version: u64,
    git_edit: Instant,
    git_working: bool,
    lsp_opened: bool,
    lsp_sent: Option<u64>, // text version that the language server has
    lsp_seen: u64,         // last text version that we looked at
    lsp_edit: Instant,     // when the text changed the last time
    diags: Vec<zein_lsp::Diagnostic>,
}

impl Doc {
    fn new(buf: Buffer) -> Self {
        let id = NEXT_DOC.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        Self { id, buf, saving: false, checking: false, recovery_source: None, backup_version: None, backing_up: false, sx: 0, sy: 0, hl: None, hl_sent: None, hl_done: None, marks: HashMap::new(), git_stale: true, git_version: 0, git_edit: now, git_working: false, lsp_opened: false, lsp_sent: None, lsp_seen: 0, lsp_edit: now, diags: vec![] }
    }
    fn lang(&self) -> Option<Lang> {
        self.buf.path.as_deref().and_then(lang_for_path)
    }
    fn name(&self) -> String {
        self.buf
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or("untitled".into(), |n| n.to_string_lossy().into_owned())
    }
}

struct Node {
    path: PathBuf,
    depth: usize,
    dir: bool,
    open: bool,
}

fn list_dir(dir: &Path, depth: usize) -> Vec<Node> {
    let mut v: Vec<Node> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            !n.starts_with('.') && n != "target"
        })
        .map(|e| Node { dir: e.path().is_dir(), path: e.path(), depth, open: false })
        .collect();
    v.sort_by_key(|n| (!n.dir, n.path.file_name().map(|s| s.to_ascii_lowercase())));
    v
}

#[derive(Clone, Copy, PartialEq)]
enum Req {
    Definition,
    Hover,
    Completion,
}

/// A view of a document. The focused pane keeps its scroll position in the document itself.
struct Pane {
    id: usize,
    doc: usize, // index in `docs`
    sx: usize,
    sy: usize,
}

#[derive(PartialEq)]
enum Focus {
    Editor,
    Sidebar,
}

struct App {
    docs: Vec<Doc>,
    active: usize,
    tree: Vec<Node>,
    sel: usize,
    sidebar: bool,
    side_width: u16,
    side_drag: bool, // the mouse drags the border of the sidebar
    body: Rect,      // the area of the sidebar and the editor in the last frame
    focus: Focus,
    keyboard_enhanced: bool,
    msg: String,
    confirm: bool, // a destructive key waits for a second press
    save_confirm: Option<(u64, Option<zein_core::storage::Revision>)>,
    disk: Option<disk::Worker>,
    disk_pending: usize,
    checked_doc: Option<u64>,
    recoveries: VecDeque<recovery::Entry>,
    restoring: bool,
    next_backup: Instant,
    quit: bool,
    clip: String, // internal clipboard. The system clipboard is the fallback for paste only.
    plugins: zein_plugin::Host,
    panes: Vec<Pane>,
    pane: usize,            // the focused pane
    pane_rects: Vec<Rect>,  // where the panes were drawn
    root: PathBuf, // the folder of the sidebar
    servers: HashMap<&'static str, lsp::State>, // by language name
    req: Option<(u64, Req)>,                    // the question that a server has to answer
    git_status: HashMap<PathBuf, char>,
    git_stale: bool,
    git: git::Worker,
    git_pending: usize, // questions that the git thread has not answered
    file_picker_id: u64,
    cfg: Config,
    worker: highlight::Worker,
    overlay: Option<Overlay>,
    find_from: usize, // where an incremental find starts
    last_query: String,
    find_regex: bool, // Find uses regular expressions
    switch_to: Option<PathBuf>, // quit, and open this folder as the project
    start: Option<start::Start>, // the start menu, while it shows
    start_rows: Vec<(u16, start::Hit)>, // where its rows are, for the mouse
    // Layout of the last frame. The mouse handler uses it.
    tab_hits: Vec<(u16, u16)>,
    top_hits: Vec<(u16, u16, keys::Cmd)>, // the buttons of the top bar
    run_request: Option<(String, Vec<String>)>,
    target: Option<icons::RunTarget>, // what the run button starts
    hover: (u16, u16),                // where the mouse is
    branch: String, // the Git branch, or empty
    terminal_bg: Option<(u8, u8, u8)>, // the background of the terminal, if it told us
    side_area: Rect,
    side_off: usize,
    edit_area: Rect,
    gutter: u16,
}

impl App {
    fn new(files: Vec<PathBuf>, cfg: Config) -> Self {
        let mut app = Self {
            docs: vec![],
            active: 0,
            tree: list_dir(&std::env::current_dir().unwrap_or_default(), 0),
            sel: 0,
            sidebar: cfg.sidebar,
            side_width: cfg.sidebar_width,
            side_drag: false,
            body: Rect::default(),
            focus: Focus::Editor,
            keyboard_enhanced: false,
            msg: String::new(),
            confirm: false,
            save_confirm: None,
            disk: None,
            disk_pending: 0,
            checked_doc: None,
            recoveries: VecDeque::new(),
            restoring: false,
            next_backup: Instant::now(),
            quit: false,
            clip: String::new(),
            plugins: zein_plugin::Host::new(),
            panes: vec![Pane { id: 0, doc: 0, sx: 0, sy: 0 }],
            pane: 0,
            pane_rects: vec![],
            root: std::env::current_dir().unwrap_or_default(),
            servers: HashMap::new(),
            req: None,
            git_status: HashMap::new(),
            git_stale: true,
            git: git::Worker::new(),
            git_pending: 0,
            file_picker_id: 0,
            cfg,
            worker: highlight::Worker::new(),
            overlay: None,
            find_from: 0,
            last_query: String::new(),
            find_regex: false,
            switch_to: None,
            start: None,
            start_rows: vec![],
            tab_hits: vec![],
            top_hits: vec![],
            run_request: None,
            target: None,
            hover: (u16::MAX, u16::MAX),
            branch: String::new(),
            terminal_bg: None,
            side_area: Rect::default(),
            side_off: 0,
            edit_area: Rect::default(),
            gutter: 4,
        };
        for f in files {
            app.open_file(f);
        }
        if app.docs.is_empty() {
            app.docs.push(Doc::new(Buffer::from_str("")));
        }
        app
    }

    /// Make pane `i` the active one. Each pane keeps its own scroll position.
    fn focus_pane(&mut self, i: usize) {
        let (sx, sy) = (self.docs[self.active].sx, self.docs[self.active].sy);
        if let Some(p) = self.panes.get_mut(self.pane) {
            (p.sx, p.sy) = (sx, sy);
        }
        self.show_pane(i);
    }

    fn show_pane(&mut self, i: usize) {
        self.pane = i;
        let p = &self.panes[self.pane];
        let (sx, sy) = (p.sx, p.sy);
        self.select_tab(p.doc);
        let d = &mut self.docs[self.active];
        (d.sx, d.sy) = (sx, sy.min(d.buf.line_count() - 1));
        if let Some(&area) = self.pane_rects.get(i) {
            self.edit_area = area;
            self.gutter = (d.buf.line_count().to_string().len() as u16 + 4).max(6);
        }
        self.focus = Focus::Editor;
    }

    fn select_tab(&mut self, i: usize) {
        self.active = i;
        let pane = &mut self.panes[self.pane];
        pane.doc = i;
        self.docs[i].buf.use_cursor(pane.id);
    }

    /// What the plugins can see of the active file.
    fn snapshot(&self, i: usize) -> zein_plugin::Snapshot {
        let d = &self.docs[i];
        let (line, col) = d.buf.line_col();
        zein_plugin::Snapshot {
            text: d.buf.text(),
            selection: d.buf.selected_text(),
            path: d.buf.path.as_ref().map(|p| p.display().to_string()),
            line: line + 1,
            col: col + 1,
        }
    }

    /// Do what a plugin asked for.
    fn apply(&mut self, i: usize, actions: Vec<zein_plugin::Action>) {
        for a in actions {
            match a {
                zein_plugin::Action::Insert(text) => self.docs[i].buf.paste(&text),
                zein_plugin::Action::Notify(text) => self.msg = text,
            }
        }
        if i == self.active {
            self.follow_cursor();
        }
    }

    fn run_plugin(&mut self, name: &str) {
        self.focus = Focus::Editor;
        let snap = self.snapshot(self.active);
        match self.plugins.run(name, &snap) {
            Ok(actions) => self.apply(self.active, actions),
            Err(e) => self.msg = format!("plugin error: {e}"),
        }
    }

    fn fire(&mut self, event: &str) {
        self.fire_at(self.active, event);
    }

    fn fire_at(&mut self, i: usize, event: &str) {
        if !self.plugins.has_hook(event) {
            return;
        }
        let snap = self.snapshot(i);
        let actions = self.plugins.fire(event, &snap, snap.path.as_deref());
        self.apply(i, actions);
    }

    fn load_plugins(&mut self) {
        let errors = Config::plugins_dir().map(|d| self.plugins.load_dir(&d)).unwrap_or_default();
        if self.plugins.has_hook("open") {
            let active = self.active;
            for i in 0..self.docs.len() {
                if self.docs[i].buf.path.is_some() {
                    self.select_tab(i);
                    self.fire("open");
                }
            }
            self.select_tab(active);
        }
        if self.msg.is_empty() && let Some(error) = errors.into_iter().next() {
            self.msg = error;
        }
    }

    fn open_tutorial(&mut self) {
        if self.docs.len() == 1 && self.docs[0].buf.path.is_none() && !self.docs[0].buf.is_dirty() {
            self.docs.clear();
        }
        self.docs.push(Doc::new(Buffer::from_str(include_str!("tutorial.txt"))));
        self.select_tab(self.docs.len() - 1);
        self.focus = Focus::Editor;
    }

    /// The files that are open, with their cursor and scroll position.
    fn session(&self) -> session::Session {
        let open: Vec<&Doc> = self.docs.iter().filter(|d| d.buf.path.is_some()).collect();
        let active = open.iter().position(|d| d.id == self.docs[self.active].id).unwrap_or(0);
        let files = open
            .iter()
            .map(|d| {
                let (line, col) = d.buf.line_col();
                let path = d.buf.path.clone().unwrap_or_default();
                session::Entry { path: std::path::absolute(&path).unwrap_or(path), line, col, sy: d.sy }
            })
            .collect();
        session::Session { files, active }
    }

    fn restore(&mut self, s: &session::Session) {
        for e in &s.files {
            self.open_file(e.path.clone());
            let d = self.doc();
            d.buf.set_cursor_at(e.line, e.col, false);
            d.sy = e.sy.min(d.buf.line_count() - 1);
        }
        self.select_tab(s.active.min(self.docs.len() - 1));
    }

    fn doc(&mut self) -> &mut Doc {
        &mut self.docs[self.active]
    }

    // ----- actions -----

    fn open_file(&mut self, path: PathBuf) {
        if let Some(i) = self.docs.iter().position(|d| d.buf.path.as_deref() == Some(&path)) {
            self.select_tab(i);
            return;
        }
        match Buffer::open(&path) {
            Ok(buf) => {
                // An empty, unsaved "untitled" tab gives way to the new file.
                if self.docs.len() == 1 && self.docs[0].buf.path.is_none() && !self.docs[0].buf.is_dirty() {
                    self.docs.clear();
                }
                self.docs.push(Doc::new(buf));
                self.select_tab(self.docs.len() - 1);
                self.focus = Focus::Editor;
                self.fire("open");
            }
            Err(e) => self.msg = format!("Cannot open {}: {e}", path.display()),
        }
    }

    fn close_tab(&mut self, i: usize, armed: bool) {
        if self.docs[i].saving {
            self.msg = "Save in progress.".into();
            return;
        }
        if self.docs[i].buf.is_dirty() && !armed {
            self.msg = "Unsaved changes. Press again to close.".into();
            self.confirm = true;
            return;
        }
        let closed = self.docs.remove(i);
        self.remove_backup(closed.id, closed.recovery_source);
        if self.docs.is_empty() {
            self.docs.push(Doc::new(Buffer::from_str("")));
        }
        let last = self.docs.len() - 1;
        for pane in &mut self.panes {
            if pane.doc > i {
                pane.doc -= 1;
            }
            pane.doc = pane.doc.min(last);
        }
        self.select_tab(self.panes[self.pane].doc);
    }

    fn activate(&mut self, i: usize) {
        let (path, depth, dir, open) = {
            let n = &self.tree[i];
            (n.path.clone(), n.depth, n.dir, n.open)
        };
        if !dir {
            return self.open_file(path);
        }
        if open {
            let end = self.tree[i + 1..]
                .iter()
                .position(|n| n.depth <= depth)
                .map_or(self.tree.len(), |p| i + 1 + p);
            self.tree.drain(i + 1..end);
        } else {
            let kids = list_dir(&path, depth + 1);
            self.tree.splice(i + 1..i + 1, kids);
        }
        self.tree[i].open = !open;
    }

    fn follow_cursor(&mut self) {
        let tab = self.cfg.tab_size;
        let h = self.edit_area.height as usize;
        let w = self.edit_area.width.saturating_sub(self.gutter + 1) as usize; // one column is the scrollbar
        let d = self.doc();
        let (l, c) = d.buf.line_col();
        if h > 0 {
            if l < d.sy {
                d.sy = l;
            } else if l >= d.sy + h {
                d.sy = l + 1 - h;
            }
        }
        if w > 0 {
            let col = width::cell_at(&d.buf.line_text(l), c, tab);
            if col < d.sx {
                d.sx = col;
            } else if col >= d.sx + w {
                d.sx = col + 1 - w;
            }
        }
    }

    // ----- language servers -----

    /// Start the server of the active file if needed, read what the servers say, and keep
    /// the text of the active file in sync.
    fn tick_lsp(&mut self) {
        let d = &self.docs[self.active];
        if let (Some(lang), Some(_)) = (d.lang(), d.buf.path.as_ref())
            && !self.servers.contains_key(lang.name())
                && let Some(cmd) = lsp::command_for(lang, &self.cfg.lsp) {
                    let state = if !lsp::exists(&cmd[0]) {
                        lsp::State::Missing(cmd[0].clone())
                    } else {
                        match zein_lsp::Client::start(&cmd, &self.root) {
                            Ok(c) => lsp::State::Running(c),
                            Err(_) => lsp::State::Stopped(cmd[0].clone()),
                        }
                    };
                    self.servers.insert(lang.name(), state);
                }
        let mut events = vec![];
        for (&name, st) in &mut self.servers {
            if let lsp::State::Running(c) = st {
                events.extend(c.poll().into_iter().map(|e| (name, e)));
            }
        }
        for (name, e) in events {
            self.on_lsp_event(name, e);
        }
        self.sync_doc(self.active, false);
    }

    /// Send the text of the active file to its server. It waits 150 ms after the last edit,
    /// unless `now` is set.
    fn sync_doc(&mut self, i: usize, now: bool) {
        let d = &mut self.docs[i];
        let version = d.buf.version();
        if d.lsp_seen != version {
            d.lsp_seen = version;
            d.lsp_edit = Instant::now();
        }
        let (Some(lang), Some(path)) = (d.lang(), lsp_path(d)) else { return };
        let Some(lsp::State::Running(c)) = self.servers.get_mut(lang.name()) else { return };
        if !c.is_ready() {
            return;
        }
        if !d.lsp_opened {
            c.open(&path, lsp::language_id(lang), version as i64, &d.buf.text());
            if c.sync_kind() == SyncKind::Incremental {
                d.buf.track_text_changes();
            }
            (d.lsp_opened, d.lsp_sent) = (true, Some(version));
        } else if d.lsp_sent != Some(version) && (now || d.lsp_edit.elapsed() >= Duration::from_millis(150)) {
            match c.sync_kind() {
                SyncKind::Incremental => {
                    if let Some(change) = d.buf.take_text_change() {
                        c.change_range(&path, version as i64, change.start, change.end, &change.text);
                    }
                }
                SyncKind::Full => c.change(&path, version as i64, &d.buf.text()),
                SyncKind::None => {}
            }
            d.lsp_sent = Some(version);
        }
    }

    fn lsp_saved(&mut self, i: usize) {
        self.sync_doc(i, true);
        let d = &self.docs[i];
        if let (Some(lang), Some(path)) = (d.lang(), lsp_path(d))
            && let Some(lsp::State::Running(c)) = self.servers.get_mut(lang.name())
                && c.is_ready() && d.lsp_opened {
                    c.save(&path);
                }
    }

    fn on_lsp_event(&mut self, name: &'static str, e: LspEvent) {
        match e {
            LspEvent::Ready => {}
            LspEvent::Exited => {
                self.servers.insert(name, lsp::State::Stopped(name.to_string()));
            }
            LspEvent::Diagnostics { path, items } => {
                if let Some(d) = self.docs.iter_mut().find(|d| lsp_path(d).as_deref() == Some(&path)) {
                    d.diags = items;
                }
            }
            LspEvent::Definition { id, locations } if self.req == Some((id, Req::Definition)) => {
                self.req = None;
                match locations.first() {
                    Some(loc) => {
                        self.open_file(loc.path.clone());
                        let b = &mut self.doc().buf;
                        let col = zein_lsp::char_col(&b.line_text(loc.line.min(b.line_count() - 1)), loc.col);
                        b.set_cursor_at(loc.line, col, false);
                        self.follow_cursor();
                    }
                    None => self.msg = "No definition found.".into(),
                }
            }
            LspEvent::Hover { id, text } if self.req == Some((id, Req::Hover)) => {
                self.req = None;
                match text {
                    Some(t) => self.overlay = Some(Overlay::Info(t.lines().map(String::from).collect())),
                    None => self.msg = "No information here.".into(),
                }
            }
            LspEvent::Completion { id, items } if self.req == Some((id, Req::Completion)) => {
                self.req = None;
                self.show_completion(items);
            }
            _ => {}
        }
    }

    fn lsp_request(&mut self, req: Req) {
        self.sync_doc(self.active, true);
        let d = &self.docs[self.active];
        let (Some(lang), Some(path)) = (d.lang(), lsp_path(d)) else {
            self.msg = "No language server for this file.".into();
            return;
        };
        let (line, col) = d.buf.line_col();
        let col = zein_lsp::utf16_col(&d.buf.line_text(line), col);
        match self.servers.get_mut(lang.name()) {
            Some(lsp::State::Running(c)) if c.is_ready() => {
                let id = match req {
                    Req::Definition => c.definition(&path, line, col),
                    Req::Hover => c.hover(&path, line, col),
                    Req::Completion => c.completion(&path, line, col),
                };
                self.req = Some((id, req));
            }
            Some(s) => self.msg = s.label(),
            None => self.msg = "No language server for this file.".into(),
        }
    }

    fn show_completion(&mut self, items: Vec<CompletionItem>) {
        let b = &self.docs[self.active].buf;
        let (line, col) = b.line_col();
        let before: Vec<char> = b.line_text(line).chars().take(col).collect();
        let prefix: String = before.iter().rev().take_while(|c| c.is_alphanumeric() || **c == '_').collect::<Vec<_>>().into_iter().rev().collect();
        let mut scored: Vec<(i64, CompletionItem)> = items.into_iter().filter_map(|i| fuzzy::score(&prefix, &i.label).map(|s| (s, i))).collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        let items: Vec<CompletionItem> = scored.into_iter().take(12).map(|s| s.1).collect();
        if items.is_empty() {
            self.msg = "No completions.".into();
        } else {
            self.overlay = Some(Overlay::Complete(Completions { items, sel: 0, prefix: prefix.chars().count() }));
        }
    }

    /// Move the cursor to the next problem after it. It wraps around.
    fn next_problem(&mut self) {
        let d = &self.docs[self.active];
        let (l, c) = d.buf.line_col();
        let mut spots: Vec<(usize, usize)> = d.diags.iter().map(|g| (g.line, zein_lsp::char_col(&d.buf.line_text(g.line.min(d.buf.line_count() - 1)), g.col))).collect();
        spots.sort();
        match spots.iter().find(|&&p| p > (l, c)).or(spots.first()) {
            Some(&(line, col)) => {
                self.doc().buf.set_cursor_at(line, col, false);
                self.follow_cursor();
            }
            None => self.msg = "No problems.".into(),
        }
    }

    /// Collect the new highlights. Ask the worker for the active tab if its text changed.
    fn tick(&mut self) {
        self.tick_disk();
        self.tick_lsp();
        for done in self.worker.results() {
            if let Some(d) = self.docs.iter_mut().find(|d| d.id == done.doc)
                && d.hl_done.is_none_or(|v| v <= done.version) {
                    d.hl = Some(done.lines);
                    d.hl_done = Some(done.version);
                }
        }
        if let Some(Overlay::Search(sb)) = &mut self.overlay {
            sb.poll();
        }
        let replies: Vec<_> = self.git.replies().collect();
        for reply in replies {
            if !matches!(reply, git::Reply::Branch(_)) {
                self.git_pending = self.git_pending.saturating_sub(1);
            }
            match reply {
                git::Reply::Status(map) => self.git_status = map,
                git::Reply::Branch(name) => self.branch = name,
                git::Reply::Marks { doc, version, marks } => {
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                        d.git_working = false;
                        if version == d.buf.version() {
                            d.marks = marks.into_iter().collect();
                        }
                    }
                }
                git::Reply::Files(id, files) => self.picker_files(id, files),
            }
        }
        if self.git_stale {
            self.git_stale = false;
            self.git_pending += 1;
            self.git.request(git::Request::Status);
        }
        for i in 0..self.docs.len() {
            if self.panes.iter().all(|p| p.doc != i) {
                continue;
            }
            let d = &mut self.docs[i];
            let Some(path) = &d.buf.path else { continue };
            let version = d.buf.version();
            if version != d.git_version {
                d.git_version = version;
                d.git_edit = Instant::now();
                d.git_stale = true;
            }
            if !d.git_stale || d.git_working || (d.buf.is_dirty() && d.git_edit.elapsed() < Duration::from_millis(120)) {
                continue;
            }
            d.git_stale = false;
            d.git_working = true;
            self.git_pending += 1;
            self.git.request(git::Request::Marks { doc: d.id, version, path: path.clone(), text: d.buf.snapshot() });
        }
        let d = &mut self.docs[self.active];
        let version = d.buf.version();
        match d.lang() {
            Some(lang) => {
                if d.hl_sent != Some(version) {
                    d.hl_sent = Some(version);
                    self.worker.request(highlight::Job { doc: d.id, version, lang, text: d.buf.snapshot() });
                }
            }
            _ => d.hl = None,
        }
    }

    /// How long to wait for a key. `None` means: until the user presses a key.
    /// A thread or a server may owe us a result, so we look again soon.
    fn wait(&self) -> Option<Duration> {
        let d = &self.docs[self.active];
        let hl_pending = d.hl_sent.is_some() && d.hl_sent != d.hl_done && d.lang().is_some();
        if hl_pending || matches!(&self.overlay, Some(Overlay::Search(sb)) if sb.running()) {
            return Some(Duration::from_millis(10));
        }
        let sync_pending = d.lsp_opened && d.lsp_sent != Some(d.buf.version());
        let marks_pending = self.panes.iter().any(|p| {
            let doc = &self.docs[p.doc];
            doc.git_stale && doc.buf.path.is_some()
        });
        if sync_pending || marks_pending || self.req.is_some() || self.git_pending > 0 || self.disk_pending > 0 {
            return Some(Duration::from_millis(30));
        }
        // A server can send problems at any time.
        let lsp = self.servers.values().any(|s| matches!(s, lsp::State::Running(_))).then_some(Duration::from_millis(100));
        lsp.into_iter().chain(self.backup_delay()).min()
    }
}

fn lsp_path(d: &Doc) -> Option<PathBuf> {
    let p = d.buf.path.as_ref()?;
    fs::canonicalize(p).or_else(|_| std::path::absolute(p)).ok()
}

fn run(term: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    // The first frame comes before git, the language server and the highlighter start.
    term.draw(|f| app.draw(f))?;
    if app.terminal_bg.is_none()
        && let Some(bg) = probe::background()
    {
        // The terminal told its colour: draw again with the tint.
        app.terminal_bg = Some(bg);
        app.cfg.theme = app.cfg.theme.clone().tinted(Some(bg));
        term.draw(|f| app.draw(f))?;
    }
    if enhanced_keyboard() {
        app.keyboard_enhanced = execute!(io::stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)).is_ok();
    }
    app.disk = Some(disk::Worker::start(&app.root));
    app.disk_pending += 1;
    app.load_plugins();
    while !app.quit {
        app.tick();
        term.draw(|f| app.draw(f))?;
        loop {
            // While the worker is busy, wake up often to show its result.
            if let Some(w) = app.wait()
                && !event::poll(w)?
            {
                break;
            }
            match event::read()? {
                Event::Mouse(m) if m.kind == MouseEventKind::Moved => {
                    // Redraw only if the mouse moved onto something else.
                    if app.on_hover(m) {
                        break;
                    }
                    continue;
                }
                Event::Key(k) => app.on_key(k),
                Event::Paste(text) => app.paste(&text),
                Event::Mouse(m) => app.on_mouse(m),
                Event::FocusGained => app.check_on_focus(),
                _ => {}
            }
            break;
        }
        if let Some((program, args)) = app.run_request.take() {
            run_outside(term, app, &program, &args)?;
        }
    }
    Ok(())
}

/// Leave the editor, run a program in the real terminal, and come back when the user presses Enter.
fn run_outside(term: &mut DefaultTerminal, app: &mut App, program: &str, args: &[String]) -> io::Result<()> {
    let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste, DisableFocusChange);
    if app.keyboard_enhanced {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    ratatui::restore();
    println!("$ {program} {}\n", args.join(" "));
    let status = std::process::Command::new(program).args(args).current_dir(&app.root).status();
    match status {
        Ok(s) => println!("\n[{s}] Press Enter to go back to Zein."),
        Err(e) => println!("\nCannot start {program}: {e}. Press Enter to go back to Zein."),
    }
    let _ = io::stdin().read_line(&mut String::new());
    *term = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste, EnableFocusChange)?;
    if app.keyboard_enhanced {
        let _ = execute!(io::stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    term.clear()
}

fn enhanced_keyboard() -> bool {
    let term = std::env::var("TERM").unwrap_or_default();
    let program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    // Crossterm's probe can wait two seconds while it owns the input lock.
    // Use known terminal identifiers so unsupported terminals can take input at once.
    cfg!(unix) && !term.starts_with("tmux") && !term.starts_with("screen") && term != "dumb"
        && std::env::var_os("TMUX").is_none_or(|v| v.is_empty())
        && std::env::var_os("STY").is_none_or(|v| v.is_empty())
        && (matches!(term.as_str(), "xterm-kitty" | "xterm-ghostty" | "wezterm")
            || matches!(program.as_str(), "kitty" | "ghostty" | "WezTerm"))
}

fn main() -> io::Result<()> {
    let (folder, mut files) = start::split_args(std::env::args_os().skip(1).map(PathBuf::from).collect());
    if let Some(folder) = folder {
        // Relative file names are relative to the folder where the user typed the command.
        files = files.into_iter().map(|f| std::path::absolute(&f).unwrap_or(f)).collect();
        if let Err(e) = std::env::set_current_dir(&folder) {
            eprintln!("zein: cannot open {}: {e}", folder.display());
            std::process::exit(1);
        }
    }
    let mut term = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste, EnableFocusChange)?;
    // One round for each project. The menu can switch to another folder, and then the next round starts.
    let mut from_menu = false;
    let result = loop {
        let (cfg, warnings) = Config::load();
        let cwd = std::env::current_dir().unwrap_or_default();
        // Without file names, the editor shows the start menu for this folder.
        let remember = files.is_empty();
        let mut app = App::new(std::mem::take(&mut files), cfg);
        // After the first round the answer is known. In the first round `run` asks after the first frame.
        app.terminal_bg = probe::cached();
        app.cfg.theme = app.cfg.theme.clone().tinted(app.terminal_bg);
        let had_session = remember && session::Session::load(&cwd).is_some();
        if remember && from_menu {
            // The user chose this folder in the menu: show its last session, or its files.
            match session::Session::load(&cwd) {
                Some(s) => app.restore(&s),
                None => {
                    app.sidebar = true;
                    app.focus = Focus::Sidebar;
                }
            }
        } else if remember {
            // The menu always shows. On the first start it offers the tour once.
            let seen = session::state_dir().map(|d| d.join("tutorial-seen"));
            let first_start = seen.as_ref().is_some_and(|p| !p.exists());
            if let Some(p) = seen.filter(|_| first_start) {
                let _ = p.parent().map(fs::create_dir_all);
                let _ = fs::write(p, "");
            }
            app.show_start(session::Session::load(&cwd), first_start);
        }
        if let Some(w) = warnings.first() {
            app.msg = w.clone();
        }
        let res = run(&mut term, &mut app);
        if app.keyboard_enhanced {
            let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        }
        // A folder is a recent project if the user opened a file in it.
        if app.docs.iter().any(|d| d.buf.path.is_some()) {
            let mut list = recent::load();
            recent::push(&mut list, cwd.clone());
            recent::save(&list);
        }
        // A session that the user did not open stays for the next start.
        if remember && !(had_session && app.docs.iter().all(|d| d.buf.path.is_none())) {
            app.session().save(&cwd);
        }
        let switch = app.switch_to.take();
        if res.is_ok() && app.quit && let Some(disk) = app.disk.take() {
            let sources = app.docs.into_iter().filter_map(|doc| doc.recovery_source).collect();
            disk.finish(sources);
        }
        match switch {
            Some(dir) if res.is_ok() && std::env::set_current_dir(&dir).is_ok() => {
                from_menu = true;
                // A new screen for the new project. `Terminal::clear` asks the terminal where the
                // cursor is and waits for the answer, so this clears with a plain code instead.
                let _ = execute!(io::stdout(), Clear(ClearType::All));
                term = DefaultTerminal::new(CrosstermBackend::new(io::stdout()))?;
            }
            _ => break res,
        }
    };
    let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste, DisableFocusChange);
    ratatui::restore();
    result
}
