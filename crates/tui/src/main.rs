mod blame;
mod config;
mod create;
mod icons;
mod probe;
mod tea;
mod disk;
mod draw;
mod git;
mod highlight;
mod keymap;
mod keys;
mod lsp;
mod lsp_edit;
mod menu;
mod overlay;
mod nav;
mod owner;
mod recent;
mod read;
mod recovery;
mod run_menu;
mod session;
mod source;
mod start;
mod targets;
mod width;
mod wrap;

use config::Config;
use overlay::{Completions, Overlay};
use zein_core::Buffer;
use zein_lsp::{CompletionItem, CompletionTrigger, Event as LspEvent, SyncKind};
use zein_syntax::{Lang, lang_for_path};
use draw::Rect;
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
    /// The last check of the file on disk failed. The timer does not repeat it.
    check_failed: bool,
    recovery_source: Option<PathBuf>,
    backup_version: Option<u64>,
    backing_up: bool,
    sx: usize, // first visible column
    sy: usize, // first visible line
    sub: usize, // with soft wrap: the first visible row of that line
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
        Self { id, buf, saving: false, checking: false, check_failed: false, recovery_source: None, backup_version: None, backing_up: false, sx: 0, sy: 0, sub: 0, hl: None, hl_sent: None, hl_done: None, marks: HashMap::new(), git_stale: true, git_version: 0, git_edit: now, git_working: false, lsp_opened: false, lsp_sent: None, lsp_seen: 0, lsp_edit: now, diags: vec![] }
    }
    fn path(&self) -> Option<&Path> {
        self.buf.path.as_deref()
    }
    fn lang(&self) -> Option<Lang> {
        self.buf.path.as_deref().and_then(lang_for_path)
    }
    /// The name of the language in `[language.NAME]` of the config file.
    fn lang_name(&self) -> Option<&'static str> {
        self.lang().map(Lang::name)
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

/// The files and folders of `dir`. A name that starts with a dot shows only if `hidden` is set, and `.git` never shows.
fn list_dir(dir: &Path, depth: usize, hidden: bool) -> Vec<Node> {
    let mut v: Vec<Node> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            (!n.starts_with('.') || (hidden && n != ".git")) && n != "target"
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
}

#[derive(Clone, Copy)]
struct AutoComplete {
    doc: u64,
    version: u64,
    at: Instant,
    trigger: CompletionTrigger,
}

#[derive(Clone, Copy)]
struct CompleteReq {
    id: u64,
    doc: u64,
    line: usize,
    start_col: usize,
    version: u64,
    manual: bool,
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
    slide: Option<(Instant, u16)>,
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
    next_poll: Instant,
    side_id: String,
    /// The config file of the user. The Settings dialog writes the changes here.
    config_file: Option<PathBuf>,
    nav: nav::Nav,
    keymap: keymap::Keymap,
    blame: blame::BlameState,
    /// A language server request that waits for its answer (format, rename, references, fixes, symbols).
    pending: Option<lsp_edit::Pending>,
    side_file: Option<PathBuf>,
    side_was_shown: bool,
    next_side: Instant,
    quit: bool,
    copy: bool,
    clip: String, // internal clipboard. The system clipboard is the fallback for paste only.
    plugins: zein_plugin::Host,
    panes: Vec<Pane>,
    pane: usize,            // the focused pane
    pane_rects: Vec<Rect>,  // where the panes were drawn
    root: PathBuf, // the folder of the sidebar
    servers: HashMap<String, lsp::State>, // by server name
    req: Option<(u64, Req)>,                    // the question that a server has to answer
    auto_complete: Option<AutoComplete>,
    complete_req: Option<CompleteReq>,
    git_status: HashMap<PathBuf, char>,
    git_stale: bool,
    git: git::Worker,
    git_pending: usize, // questions that the git thread has not answered
    file_picker_id: u64,
    cfg: Config,
    worker: highlight::Worker,
    overlay: Option<Overlay>,
    source: source::Source,
    find_from: usize, // where an incremental find starts
    last_query: String,
    find_regex: bool, // Find uses regular expressions
    switch_to: Option<PathBuf>, // quit, and open this folder as the project
    start: Option<start::Start>, // the start menu, while it shows
    run_request: Option<targets::Run>,
    target: Option<targets::Target>, // what the run button starts
    target_default: Option<targets::Target>, // the first target of the list, if the user chose none
    target_for: Option<Option<PathBuf>>,     // the file that `target_default` is for
    target_stale: bool,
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
            tree: list_dir(&std::env::current_dir().unwrap_or_default(), 0, cfg.show_hidden),
            sel: 0,
            sidebar: cfg.sidebar,
            side_width: cfg.sidebar_width,
            slide: None,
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
            next_poll: Instant::now() + disk::POLL,
            side_id: owner::new_id(),
            config_file: config::Config::path(),
            nav: nav::Nav::default(),
            keymap: keymap::Keymap::default(),
            blame: blame::BlameState::default(),
            pending: None,
            side_file: owner::path_for(&std::env::current_dir().unwrap_or_default()),
            side_was_shown: false,
            next_side: Instant::now(),
            quit: false,
            clip: String::new(),
            copy: false,
            plugins: zein_plugin::Host::new(),
            panes: vec![Pane { id: 0, doc: 0, sx: 0, sy: 0 }],
            pane: 0,
            pane_rects: vec![],
            root: std::env::current_dir().unwrap_or_default(),
            servers: HashMap::new(),
            req: None,
            auto_complete: None,
            complete_req: None,
            git_status: HashMap::new(),
            git_stale: true,
            git: git::Worker::new(),
            git_pending: 0,
            file_picker_id: 0,
            cfg,
            worker: highlight::Worker::new(),
            overlay: None,
            source: source::Source::default(),
            find_from: 0,
            last_query: String::new(),
            find_regex: false,
            switch_to: None,
            start: None,
            run_request: None,
            target: None,
            target_default: None,
            target_for: None,
            target_stale: false,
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
            self.gutter = draw::gutter_width(d.buf.line_count(), self.cfg.line_numbers);
        }
        self.focus = Focus::Editor;
    }

    fn select_tab(&mut self, i: usize) {
        self.cancel_completion();
        if matches!(self.overlay, Some(Overlay::Complete(_))) {
            self.overlay = None;
        }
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
            self.remember();
            return self.open_file(path);
        }
        if open {
            let end = self.tree[i + 1..]
                .iter()
                .position(|n| n.depth <= depth)
                .map_or(self.tree.len(), |p| i + 1 + p);
            self.tree.drain(i + 1..end);
        } else {
            let kids = list_dir(&path, depth + 1, self.cfg.show_hidden);
            self.tree.splice(i + 1..i + 1, kids);
        }
        self.tree[i].open = !open;
    }

    fn follow_cursor(&mut self) {
        if self.cfg.soft_wrap {
            return self.follow_cursor_wrapped();
        }
        let margin = self.cfg.scroll_margin;
        let tab = self.cfg.tab_size_for(self.docs[self.active].lang_name());
        let h = self.edit_area.height as usize;
        let w = self.edit_area.width.saturating_sub(self.gutter + 1) as usize; // one column is the scrollbar
        let d = self.doc();
        let (l, c) = d.buf.line_col();
        if h > 0 {
            d.sy = scroll_top(d.sy, l, h, margin.min(h.saturating_sub(1) / 2), d.buf.line_count());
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
        if let Some(spec) = d.buf.path.as_deref().and_then(|p| lsp::spec_for(p, &self.cfg.lsp))
            && !self.servers.contains_key(&spec.key) {
                    let cmd = spec.cmd;
                    let state = match lsp::find_program(&cmd[0], &self.root) {
                        None => lsp::State::Missing(cmd[0].clone()),
                        Some(program) => {
                            let mut full = cmd.clone();
                            full[0] = program.to_string_lossy().into_owned();
                            match zein_lsp::Client::start_with(&full, &self.root, lsp::init_options(&spec.key, &self.root)) {
                                Ok(c) => lsp::State::Running(c),
                                Err(_) => lsp::State::Stopped(cmd[0].clone()),
                            }
                        }
                    };
                    self.servers.insert(spec.key, state);
                }
        let mut events = vec![];
        for (name, st) in &mut self.servers {
            if let lsp::State::Running(c) = st {
                events.extend(c.poll().into_iter().map(|e| (name.clone(), e)));
            }
        }
        for (name, e) in events {
            self.on_lsp_event(name, e);
        }
        self.sync_doc(self.active, false);
        self.tick_pending();
        if let Some(pending) = self.auto_complete
            && Instant::now() >= pending.at
        {
            self.auto_complete = None;
            let d = &self.docs[self.active];
            if self.focus == Focus::Editor
                && self.start.is_none()
                && matches!(self.overlay, None | Some(Overlay::Complete(_)))
                && d.id == pending.doc
                && d.buf.version() == pending.version
                && d.buf.extra_selections().is_empty()
            {
                self.request_completion(pending.trigger, false);
            }
        }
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
        let (Some(spec), Some(path)) = (d.path().and_then(|p| lsp::spec_for(p, &self.cfg.lsp)), lsp_path(d)) else { return };
        let Some(lsp::State::Running(c)) = self.servers.get_mut(&spec.key) else { return };
        if !c.is_ready() {
            return;
        }
        if !d.lsp_opened {
            c.open(&path, &spec.id, version as i64, &d.buf.text());
            if c.sync_kind() == SyncKind::Incremental {
                d.buf.track_text_changes();
            }
            (d.lsp_opened, d.lsp_sent) = (true, Some(version));
        } else if d.lsp_sent != Some(version) && (now || d.lsp_edit.elapsed() >= sync_delay(c.sync_kind(), d.buf.line_count())) {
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
        if let (Some(spec), Some(path)) = (d.path().and_then(|p| lsp::spec_for(p, &self.cfg.lsp)), lsp_path(d))
            && let Some(lsp::State::Running(c)) = self.servers.get_mut(&spec.key)
                && c.is_ready() && d.lsp_opened {
                    c.save(&path);
                }
    }

    fn on_lsp_event(&mut self, name: String, e: LspEvent) {
        match e {
            LspEvent::Ready => {}
            LspEvent::Exited => {
                let state = lsp::State::Stopped(name.clone());
                self.servers.insert(name, state);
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
                        self.remember();
                        self.open_file(loc.path.clone());
                        let b = &mut self.doc().buf;
                        let col = zein_lsp::char_col(&b.line_text(loc.line.min(b.line_count() - 1)), loc.col);
                        b.set_cursor_at(loc.line, col, false);
                        self.follow_cursor();
                    }
                    None => self.msg = "No definition found.".into(),
                }
            }
            e @ (LspEvent::Format { .. } | LspEvent::References { .. } | LspEvent::Rename { .. } | LspEvent::Actions { .. } | LspEvent::Symbols { .. } | LspEvent::Failed { .. }) => self.lsp_answer(e),
            LspEvent::Hover { id, text } if self.req == Some((id, Req::Hover)) => {
                self.req = None;
                match text {
                    Some(t) => self.overlay = Some(Overlay::Info(t.lines().map(String::from).collect())),
                    None => self.msg = "No information here.".into(),
                }
            }
            LspEvent::Completion { id, items, incomplete }
                if self.complete_req.is_some_and(|r| r.id == id) =>
            {
                let req = self.complete_req.take().unwrap();
                self.finish_completion(req, items, incomplete);
            }
            _ => {}
        }
    }

    fn lsp_request(&mut self, req: Req) {
        self.sync_doc(self.active, true);
        let d = &self.docs[self.active];
        let (Some(spec), Some(path)) = (d.path().and_then(|p| lsp::spec_for(p, &self.cfg.lsp)), lsp_path(d)) else {
            self.msg = "No language server for this file.".into();
            return;
        };
        let (line, col) = d.buf.line_col();
        let col = zein_lsp::utf16_col(&d.buf.line_text(line), col);
        match self.servers.get_mut(&spec.key) {
            Some(lsp::State::Running(c)) if c.is_ready() => {
                let id = match req {
                    Req::Definition => c.definition(&path, line, col),
                    Req::Hover => c.hover(&path, line, col),
                };
                self.req = Some((id, req));
            }
            Some(s) => self.msg = s.label(),
            None => self.msg = "No language server for this file.".into(),
        }
    }

    fn type_editor_char(&mut self, c: char) {
        let pairs = self.cfg.auto_pairs;
        let b = &mut self.doc().buf;
        if pairs {
            b.type_char(c);
        } else {
            b.insert_str(c.encode_utf8(&mut [0; 4]));
        }
        self.follow_cursor();
    }

    fn cancel_completion(&mut self) {
        self.auto_complete = None;
        self.complete_req = None;
    }

    fn active_completion_server(&self) -> Option<&zein_lsp::Client> {
        let spec = lsp::spec_for(self.docs[self.active].path()?, &self.cfg.lsp)?;
        match self.servers.get(&spec.key) {
            Some(lsp::State::Running(c)) if c.is_ready() && c.can_complete() => Some(c),
            _ => None,
        }
    }

    fn after_trigger(&self, line: &str, col: usize) -> bool {
        let Some(prev) = col.checked_sub(1).and_then(|i| line.chars().nth(i)) else { return false };
        self.active_completion_server().is_some_and(|c| c.trigger_characters().contains(&prev))
    }

    fn schedule_completion(&mut self, trigger: CompletionTrigger, delay: Duration) {
        let d = &self.docs[self.active];
        let (line, col) = d.buf.line_col();
        let start_col = ident_start(&d.buf.line_text(line), col);
        if self.complete_req.is_some_and(|r| r.doc != d.id || r.line != line || r.start_col != start_col) {
            self.complete_req = None;
        }
        self.auto_complete = Some(AutoComplete {
            doc: d.id,
            version: d.buf.version(),
            at: Instant::now() + delay,
            trigger,
        });
    }

    fn maybe_auto_complete(&mut self, typed: char) {
        if self.focus != Focus::Editor
            || !self.cfg.auto_complete
            || self.start.is_some()
            || !self.docs[self.active].buf.extra_selections().is_empty()
        {
            self.cancel_completion();
            return;
        }
        let Some(triggers) = self.active_completion_server().map(|c| c.trigger_characters().to_vec()) else {
            self.cancel_completion();
            return;
        };
        if !typed.is_whitespace() && triggers.contains(&typed) {
            self.schedule_completion(CompletionTrigger::Character(typed), Duration::from_millis(50));
            return;
        }
        if is_ident(typed) {
            let b = &self.docs[self.active].buf;
            let (line, col) = b.line_col();
            let text = b.line_text(line);
            let start = ident_start(&text, col);
            if text.chars().nth(start).is_some_and(|c| c.is_alphabetic() || c == '_') {
                self.schedule_completion(CompletionTrigger::Invoked, Duration::from_millis(150));
                return;
            }
        }
        self.cancel_completion();
    }

    fn update_completion(&mut self, mut c: Completions) {
        let d = &self.docs[self.active];
        let (line, col) = d.buf.line_col();
        let text = d.buf.line_text(line);
        if d.id != c.doc
            || !d.buf.extra_selections().is_empty()
            || line != c.line
            || col < c.start_col
            || ident_start(&text, col) != c.start_col
        {
            self.cancel_completion();
            return;
        }
        if col == c.start_col && !c.manual && !self.after_trigger(&text, c.start_col) {
            self.cancel_completion();
            return;
        }
        let prefix: String = text.chars().skip(c.start_col).take(col - c.start_col).collect();
        c.refilter(&prefix);
        let incomplete = c.incomplete;
        if c.should_hide(&prefix) {
            if incomplete && !prefix.is_empty() {
                self.schedule_completion(CompletionTrigger::Incomplete, Duration::from_millis(150));
            } else {
                self.cancel_completion();
            }
            return;
        }
        self.overlay = Some(Overlay::Complete(c));
        if incomplete {
            self.schedule_completion(CompletionTrigger::Incomplete, Duration::from_millis(150));
        }
    }

    fn request_completion(&mut self, trigger: CompletionTrigger, manual: bool) {
        self.auto_complete = None;
        self.sync_doc(self.active, true);
        let d = &self.docs[self.active];
        let (Some(spec), Some(path)) = (d.path().and_then(|p| lsp::spec_for(p, &self.cfg.lsp)), lsp_path(d)) else {
            if manual {
                self.msg = "No language server for this file.".into();
            }
            return;
        };
        let (line, col) = d.buf.line_col();
        let text = d.buf.line_text(line);
        let start_col = ident_start(&text, col);
        let utf16 = zein_lsp::utf16_col(&text, col);
        let (doc_id, version) = (d.id, d.buf.version());
        match self.servers.get_mut(&spec.key) {
            Some(lsp::State::Running(c)) if c.is_ready() && (manual || c.can_complete()) => {
                let id = c.completion_with(&path, line, utf16, trigger);
                self.complete_req = Some(CompleteReq { id, doc: doc_id, line, start_col, version, manual });
            }
            Some(s) if manual => self.msg = s.label(),
            None if manual => self.msg = "No language server for this file.".into(),
            _ => {}
        }
    }

    fn finish_completion(&mut self, req: CompleteReq, items: Vec<CompletionItem>, incomplete: bool) {
        if self.focus != Focus::Editor
            || self.start.is_some()
            || !matches!(self.overlay, None | Some(Overlay::Complete(_)))
        {
            return;
        }
        let d = &self.docs[self.active];
        if d.id != req.doc || !d.buf.extra_selections().is_empty() {
            return;
        }
        let (line, col) = d.buf.line_col();
        let text = d.buf.line_text(line);
        if line != req.line || col < req.start_col || ident_start(&text, col) != req.start_col {
            return;
        }
        if !req.manual && col == req.start_col && !self.after_trigger(&text, req.start_col) {
            if matches!(self.overlay, Some(Overlay::Complete(_))) {
                self.overlay = None;
            }
            return;
        }
        let prefix: String = text.chars().skip(req.start_col).take(col - req.start_col).collect();
        let comp = Completions::new(items, &prefix, req.doc, req.line, req.start_col, incomplete, req.manual);
        let version_changed = d.buf.version() != req.version;
        if comp.should_hide(&prefix) {
            if matches!(self.overlay, Some(Overlay::Complete(_))) {
                self.overlay = None;
            }
            if req.manual && comp.hits.is_empty() {
                self.msg = "No completions.".into();
            }
            return;
        }
        self.overlay = Some(Overlay::Complete(comp));
        if !incomplete {
            self.auto_complete = None;
        } else if version_changed {
            self.schedule_completion(CompletionTrigger::Incomplete, Duration::from_millis(150));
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
        self.refresh_default_target();
        self.tick_disk();
        self.tick_sidebar();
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
                git::Reply::Blame { doc, version, line, blame } => self.on_blame(doc, version, line, blame),
                git::Reply::Op(done) => self.source_done(done),
            }
        }
        self.tick_blame();
        if self.git_stale {
            self.git_stale = false;
            self.git_pending += 1;
            self.git.request(git::Request::Status);
            if self.source.side || matches!(self.overlay, Some(Overlay::Source)) {
                self.git_pending += 1;
                self.git.request(git::Request::Op(git::Op::Refresh));
            }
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
        if self.slide.is_some() || hl_pending || matches!(&self.overlay, Some(Overlay::Search(sb)) if sb.running()) {
            return Some(Duration::from_millis(10));
        }
        let sync_pending = d.lsp_opened && d.lsp_sent != Some(d.buf.version());
        let marks_pending = self.panes.iter().any(|p| {
            let doc = &self.docs[p.doc];
            doc.git_stale && doc.buf.path.is_some()
        });
        if sync_pending
            || marks_pending
            || self.req.is_some()
            || self.auto_complete.is_some()
            || self.complete_req.is_some()
            || self.git_pending > 0
            || self.disk_pending > 0
        {
            return Some(Duration::from_millis(30));
        }
        // A server can send problems at any time.
        let lsp = self.servers.values().any(|s| matches!(s, lsp::State::Running(_))).then_some(Duration::from_millis(100));
        lsp.into_iter().chain(self.backup_delay()).chain(self.poll_delay()).chain(self.autosave_delay()).chain(self.pending_delay()).chain(self.blame_delay()).chain(self.side_delay()).min()
    }
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn ident_start(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().take(col).collect();
    let len = chars.iter().rev().take_while(|c| is_ident(**c)).count();
    chars.len() - len
}

fn lsp_path(d: &Doc) -> Option<PathBuf> {
    let p = d.buf.path.as_ref()?;
    fs::canonicalize(p).or_else(|_| std::path::absolute(p)).ok()
}

fn enhanced_keyboard() -> bool {
    let term = std::env::var("TERM").unwrap_or_default();
    let program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    // Some terminals send Ctrl+H for Backspace until they report keyboard support.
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
    // One round for each project. The menu can switch to another folder, and then the next round starts.
    let mut from_menu = false;
    loop {
        let (cfg, warnings) = Config::load();
        let cwd = std::env::current_dir().unwrap_or_default();
        session::migrate(&cwd);
        // Without file names, the editor shows the start menu for this folder.
        let remember = files.is_empty();
        let mut app = App::new(std::mem::take(&mut files), cfg);
        app.terminal_bg = std::env::var("ZEIN_BG").ok().and_then(|v| probe::parse_hex(&v));
        app.keyboard_enhanced = enhanced_keyboard();
        app.cfg.theme = app.cfg.theme.clone().tinted(app.terminal_bg);
        // The first editor of a folder owns its session. A later editor in another pane does not save it.
        let session_lock = remember.then(|| session::lock(&cwd)).flatten();
        let (keymap, key_warnings) = keymap::Keymap::load();
        app.keymap = keymap;
        let warnings: Vec<String> = warnings.into_iter().chain(key_warnings).collect();
        app.settle_sidebar();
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
        let res = tea::run(&mut app);
        // A folder is a recent project if the user opened a file in it.
        if app.docs.iter().any(|d| d.buf.path.is_some()) {
            let mut list = recent::load();
            recent::push(&mut list, cwd.clone());
            recent::save(&list);
        }
        // A session that the user did not open stays for the next start.
        if session_lock.is_some() && !(had_session && app.docs.iter().all(|d| d.buf.path.is_none())) {
            app.session().save(&cwd);
        }
        app.release_sidebar();
        let switch = app.switch_to.take();
        if res.is_ok() && app.quit && let Some(disk) = app.disk.take() {
            let sources = app.docs.into_iter().filter_map(|doc| doc.recovery_source).collect();
            disk.finish(sources);
        }
        match switch {
            Some(dir) if res.is_ok() && std::env::set_current_dir(&dir).is_ok() => {
                from_menu = true;
            }
            _ => break res,
        }
    }
}

/// How long to wait after the last edit before the text goes to the language server. A server
/// that wants the whole text on each change gets less of them for a large file.
fn sync_delay(kind: SyncKind, lines: usize) -> Duration {
    match kind {
        SyncKind::Full => Duration::from_millis((150 + lines as u64 / 20).min(1000)),
        _ => Duration::from_millis(150),
    }
}

/// The first visible line, so that `line` stays `margin` lines away from the top and the bottom edge.
/// The margin stops at the start and the end of the file.
fn scroll_top(top: usize, line: usize, height: usize, margin: usize, lines: usize) -> usize {
    let above = line.saturating_sub(margin);
    let below = (line + margin).min(lines.saturating_sub(1));
    if above < top {
        above
    } else if below >= top + height {
        below + 1 - height
    } else {
        top
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    #[test]
    fn the_view_keeps_a_margin_around_the_cursor() {
        // 10 rows, 100 lines. Margin 0 scrolls only when the cursor leaves the view.
        assert_eq!(scroll_top(0, 9, 10, 0, 100), 0);
        assert_eq!(scroll_top(0, 10, 10, 0, 100), 1);
        // Margin 3: the cursor on row 7 (line 7) is too near the bottom edge.
        assert_eq!(scroll_top(0, 6, 10, 3, 100), 0);
        assert_eq!(scroll_top(0, 7, 10, 3, 100), 1);
        assert_eq!(scroll_top(20, 22, 10, 3, 100), 19);
        // The margin does not go past the first or the last line.
        assert_eq!(scroll_top(5, 0, 10, 3, 100), 0);
        assert_eq!(scroll_top(90, 99, 10, 3, 100), 90);
        assert_eq!(scroll_top(0, 99, 10, 3, 100), 90);
    }
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    #[test]
    fn hidden_files_show_only_when_asked_and_git_never_shows() {
        let dir = tempfile::tempdir().unwrap();
        for d in [".git", ".config", "target", "src"] {
            fs::create_dir(dir.path().join(d)).unwrap();
        }
        fs::write(dir.path().join(".env"), "").unwrap();
        fs::write(dir.path().join("a.txt"), "").unwrap();
        let names = |hidden| list_dir(dir.path(), 0, hidden).into_iter().map(|n| n.path.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names(false), ["src", "a.txt"]);
        assert_eq!(names(true), [".config", "src", ".env", "a.txt"]);
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn a_big_file_waits_longer_only_with_full_sync() {
        let ms = |kind, lines| sync_delay(kind, lines).as_millis();
        assert_eq!(ms(SyncKind::Full, 100), 155);
        assert_eq!(ms(SyncKind::Full, 10_000), 650);
        assert_eq!(ms(SyncKind::Full, 10_000_000), 1000);
        assert_eq!(ms(SyncKind::Incremental, 10_000_000), 150);
        assert_eq!(ms(SyncKind::None, 10_000_000), 150);
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    use config::{Config, SETTINGS};
    use crossterm::event::KeyCode;

    fn app(dir: &Path) -> App {
        let mut app = App::new(vec![], Config::parse("").0);
        app.config_file = Some(dir.join("config.toml"));
        app
    }

    fn row(key: &str) -> usize {
        SETTINGS.iter().position(|s| s.key == key).unwrap()
    }

    #[test]
    fn a_change_works_at_once_and_goes_to_the_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        std::fs::write(dir.path().join("config.toml"), "# mine\ntab_size = 2\n\n[colors]\nkeyword = \"#ff0000\"\n").unwrap();
        app.cfg.tab_size = 2;
        app.settings_key(row("tab_size"), KeyCode::Right);
        app.settings_key(row("tab_size"), KeyCode::Right);
        app.settings_key(row("tab_size"), KeyCode::Left);
        assert_eq!(app.cfg.tab_size, 3);
        app.settings_key(row("scroll_margin"), KeyCode::Enter);
        app.settings_key(row("line_numbers"), KeyCode::Char(' '));
        assert_eq!((app.cfg.scroll_margin, app.cfg.line_numbers), (1, false));
        let text = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
        assert_eq!(text, "# mine\ntab_size = 3\nscroll_margin = 1\nline_numbers = false\n\n[colors]\nkeyword = \"#ff0000\"\n");
        assert!(app.msg.is_empty(), "{}", app.msg);
    }

    #[test]
    fn some_settings_change_the_screen_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings_key(row("theme"), KeyCode::Right);
        assert_eq!(app.cfg.theme.name, "zein-dark");
        app.settings_key(row("sidebar_width"), KeyCode::Right);
        assert_eq!(app.side_width, 30);
        app.settings_key(row("sidebar"), KeyCode::Right);
        assert!(!app.sidebar);
    }

    #[test]
    fn the_dialog_lists_every_setting_and_scrolls() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        let last = SETTINGS.len();
        app.overlay = Some(Overlay::Settings(last));
        let d = app.dialog(24, 14);
        assert_eq!(d["selected"], last);
        let rows = d["rows"].as_array().unwrap();
        assert!(rows.len() < last + 1, "a short window shows part of the list");
        assert_eq!(d["rows"][rows.len() - 1][0], "Edit config.toml");
        assert_eq!(d["offset"].as_u64().unwrap() as usize + rows.len(), last + 1);
        app.overlay = Some(Overlay::Settings(row("auto_pairs")));
        let d = app.dialog(100, 60);
        assert_eq!(d["rows"].as_array().unwrap().len(), last + 1);
        assert_eq!(d["rows"][row("auto_pairs")], serde_json::json!(["Auto pairs", "On"]));
        assert!(d["sub"].as_str().unwrap().starts_with("Editor"));
        assert!(d["hint"].as_str().unwrap().contains("closing"));
    }
}

#[cfg(all(test, unix))]
mod completion_tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn item(label: &str, insert: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            insert: insert.into(),
            detail: String::new(),
            filter: insert.into(),
            sort: String::new(),
        }
    }

    fn ready_app(text: &str, triggers: &str, items_json: &str, incomplete: bool) -> App {
        let mut app = App::new(vec![], Config::parse("").0);
        let mut buf = Buffer::from_str(text);
        buf.path = Some(PathBuf::from("test.rs"));
        buf.end();
        app.docs[0] = Doc::new(buf);
        let init = format!(
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"capabilities":{{"textDocumentSync":2,"completionProvider":{{"triggerCharacters":[{triggers}]}}}}}}}}"#
        );
        let script = format!(
            concat!(
                "printf 'Content-Length: {}\\r\\n\\r\\n{}'; ",
                "while IFS= read -r h; do ",
                "  h=${{h%$(printf '\\r')}}; ",
                "  case \"$h\" in Content-Length:*) len=${{h#Content-Length: }};; ",
                "  '') body=$(dd bs=1 count=\"$len\" 2>/dev/null); ",
                "      case \"$body\" in *'\"textDocument/completion\"'*) ",
                "          id=$(printf '%s' \"$body\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p'); ",
                "          res='{{\"jsonrpc\":\"2.0\",\"id\":'\"$id\"',\"result\":{{\"isIncomplete\":{},\"items\":{}}}}}'; ",
                "          n=$(printf '%s' \"$res\" | wc -c | tr -d ' '); ",
                "          printf 'Content-Length: %s\\r\\n\\r\\n%s' \"$n\" \"$res\";; ",
                "      esac;; ",
                "  esac; ",
                "done"
            ),
            init.len(),
            init,
            incomplete,
            items_json
        );
        let cmd = ["sh".to_string(), "-c".to_string(), script];
        let client = zein_lsp::Client::start(&cmd, Path::new(".")).unwrap();
        app.servers.insert("rust".into(), lsp::State::Running(client));
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            app.tick_lsp();
            if matches!(app.servers.get("rust"), Some(lsp::State::Running(c)) if c.is_ready()) {
                return app;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("mock language server did not become ready");
    }

    fn wait_for_popup(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            app.tick_lsp();
            if matches!(app.overlay, Some(Overlay::Complete(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("completion popup did not open");
    }

    #[test]
    fn typing_trigger_char_opens_and_filters_completions_live() {
        let items = r#"[{"label":"push(…)","filterText":"push","insertText":"push"},{"label":"pop(…)","filterText":"pop","insertText":"pop"},{"label":"len(…)","filterText":"len","insertText":"len"}]"#;
        let mut app = ready_app("vec", r#"".""#, items, false);
        app.on_key(key(KeyCode::Char('.')));
        assert!(app.auto_complete.is_some());
        wait_for_popup(&mut app);

        // Typing identifier letters narrows the open popup without closing it.
        app.on_key(key(KeyCode::Char('p')));
        let Some(Overlay::Complete(c)) = &app.overlay else { panic!("popup closed") };
        assert_eq!(c.hits.len(), 2);
        app.on_key(key(KeyCode::Char('u')));
        let Some(Overlay::Complete(c)) = &app.overlay else { panic!("popup closed") };
        assert_eq!(c.hits.len(), 1);
        assert_eq!(c.selected().unwrap().insert, "push");

        // Backspace widens the filter back to two matches, then back to all three after '.'.
        app.on_key(key(KeyCode::Backspace));
        let Some(Overlay::Complete(c)) = &app.overlay else { panic!("popup closed") };
        assert_eq!(c.hits.len(), 2);
        app.on_key(key(KeyCode::Backspace));
        let Some(Overlay::Complete(c)) = &app.overlay else { panic!("popup closed") };
        assert_eq!(c.hits.len(), 3);

        // Accepting replaces the newly typed prefix.
        app.on_key(key(KeyCode::Char('l')));
        app.on_key(key(KeyCode::Enter));
        assert!(app.overlay.is_none());
        assert_eq!(app.doc().buf.text(), "vec.len");
    }

    #[test]
    fn exact_single_match_hides_auto_popup_so_enter_inserts_newline() {
        let items = r#"[{"label":"return","insertText":"return"}]"#;
        let mut app = ready_app("retur", r#"".""#, items, false);
        app.on_key(key(KeyCode::Char('n')));
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            app.tick_lsp();
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(app.overlay.is_none());
        app.on_key(key(KeyCode::Enter));
        assert_eq!(app.doc().buf.text(), "return\n");
    }

    #[test]
    fn digits_spaces_and_escape_do_not_pop_up_completions() {
        let items = r#"[{"label":"foo","insertText":"foo"}]"#;
        let mut app = ready_app("", r#"".""#, items, false);
        app.on_key(key(KeyCode::Char('1')));
        assert!(app.auto_complete.is_none());
        app.on_key(key(KeyCode::Char(' ')));
        assert!(app.auto_complete.is_none());

        app.on_key(key(KeyCode::Char('f')));
        assert!(app.auto_complete.is_some());
        app.on_key(key(KeyCode::Esc));
        assert!(app.auto_complete.is_none());
        assert!(app.complete_req.is_none());
    }

    #[test]
    fn stale_completion_response_after_cursor_move_is_ignored() {
        let mut app = App::new(vec![], Config::parse("").0);
        app.docs[0] = Doc::new(Buffer::from_str("fo\nbar"));
        app.doc().buf.set_cursor_at(0, 2, false);
        let req = CompleteReq {
            id: 9,
            doc: app.docs[0].id,
            line: 0,
            start_col: 0,
            version: app.docs[0].buf.version(),
            manual: false,
        };
        app.complete_req = Some(req);
        // Cursor moves to another line before the server answers.
        app.doc().buf.set_cursor_at(1, 0, false);
        app.on_lsp_event(
            "rust".into(),
            LspEvent::Completion {
                id: 9,
                items: vec![item("foo", "foo")],
                incomplete: false,
            },
        );
        assert!(app.overlay.is_none());
    }

    #[test]
    fn incomplete_list_schedules_requery_when_typing() {
        let items = r#"[{"label":"println","insertText":"println"},{"label":"print","insertText":"print"}]"#;
        let mut app = ready_app("", r#"".""#, items, true);
        app.on_key(key(KeyCode::Char('p')));
        wait_for_popup(&mut app);
        assert!(app.auto_complete.is_none());
        app.on_key(key(KeyCode::Char('r')));
        assert!(matches!(app.overlay, Some(Overlay::Complete(_))));
        assert!(app.auto_complete.is_some());
    }
}
