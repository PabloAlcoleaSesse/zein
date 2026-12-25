//! The start menu. It shows when `zen` starts without file names.
//!
//! It lists the last session of the folder, the recent files and the entries of the folder.
//! The user types to search, or types a path or a new file name.

use super::{App, Focus, create, recent, session::Session};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthStr;
use zen_core::fuzzy;

pub(super) enum Target {
    Tutorial,
    Session,
    Project(PathBuf), // a recent folder
    File(PathBuf),
    Dir(PathBuf),
}

pub(super) struct Item {
    pub(super) label: String,
    pub(super) detail: String,
    pub(super) target: Target,
    pub(super) in_folder: bool, // false: the recent section
}

/// What a row of the list does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Hit {
    Item(usize),
    Create, // make a file with the typed name
}

pub(super) struct Start {
    pub(super) query: String,
    pub(super) sel: usize,
    pub(super) items: Vec<Item>,
    pub(super) session: Option<Session>,
    pub(super) name: Option<String>, // for the greeting
    pub(super) dir: PathBuf,         // the folder that the menu shows
}

/// A path for people: the home folder is `~`.
pub(super) fn short(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The entries of a folder, folders first, each part sorted by name. Hidden entries and build folders are left out.
pub(super) fn list_dir(dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && name != "target" && name != "node_modules"
        })
        .map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()))))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.file_name().map(|n| n.to_ascii_lowercase()).cmp(&b.0.file_name().map(|n| n.to_ascii_lowercase()))));
    out
}

impl Start {
    /// `folder` is the top level of the project, as (path, is a folder).
    /// On the first start, the first row is the tour.
    /// `recent` holds the folders that were open lately. `root` is the folder that is open now.
    pub(super) fn new(session: Option<Session>, recent: &[PathBuf], folder: &[(PathBuf, bool)], home: Option<&Path>, root: &Path, first_start: bool) -> Self {
        let mut items = vec![];
        if first_start {
            items.push(Item { label: "Take the tour".into(), detail: "a short tutorial".into(), target: Target::Tutorial, in_folder: false });
        }
        if let Some(s) = &session {
            let detail = match s.files.len() {
                1 => "1 file".to_string(),
                n => format!("{n} files"),
            };
            items.push(Item { label: "Continue where you stopped".into(), detail, target: Target::Session, in_folder: false });
        }
        for path in recent.iter().filter(|p| *p != root && p.is_dir()).take(8) {
            let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let detail = path.parent().map_or(String::new(), |p| short(p, home));
            items.push(Item { label: name, detail, target: Target::Project(path.clone()), in_folder: false });
        }
        for (path, is_dir) in folder {
            let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let (label, target) = if *is_dir { (format!("{name}/"), Target::Dir(path.clone())) } else { (name, Target::File(path.clone())) };
            let detail = if *is_dir && path.join(".git").exists() { "git".to_string() } else { String::new() };
            items.push(Item { label, detail, target, in_folder: true });
        }
        Self { query: String::new(), sel: 0, items, session, name: None, dir: root.to_path_buf() }
    }

    /// Show the entries of another folder. The recent folders stay.
    pub(super) fn browse(&mut self, dir: &Path) {
        let keep = self.items.iter().filter(|i| !i.in_folder).count();
        self.items.truncate(self.items.iter().position(|i| i.in_folder).unwrap_or(self.items.len()));
        for (path, is_dir) in list_dir(dir) {
            let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let (label, target) = if is_dir { (format!("{name}/"), Target::Dir(path.clone())) } else { (name, Target::File(path.clone())) };
            let detail = if is_dir && path.join(".git").exists() { "git".to_string() } else { String::new() };
            self.items.push(Item { label, detail, target, in_folder: true });
        }
        self.dir = dir.to_path_buf();
        self.query.clear();
        // Start on the first entry of the folder, below the recent folders.
        self.sel = keep;
    }

    /// Go to the parent folder. Returns false at the top.
    pub(super) fn up(&mut self) -> bool {
        match self.dir.parent().map(Path::to_path_buf) {
            Some(parent) => {
                let from = self.dir.clone();
                self.browse(&parent);
                // Select the folder that we came from.
                if let Some(i) = self.items.iter().position(|i| matches!(&i.target, Target::Dir(p) if *p == from)) {
                    self.sel = i;
                }
                true
            }
            None => false,
        }
    }

    /// The rows that match the query. Without a query, all rows in their order.
    /// With a query, the best match is first, and a last row offers to make a file of that name.
    pub(super) fn hits(&self) -> Vec<Hit> {
        let query = self.query.trim();
        if query.is_empty() {
            return (0..self.items.len()).map(Hit::Item).collect();
        }
        let mut scored: Vec<(i64, usize)> = (self.items.iter().enumerate())
            .filter_map(|(i, item)| fuzzy::score(query, &format!("{} {}", item.label, item.detail)).map(|s| (s, i)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let exact = self.items.iter().any(|i| i.label.trim_end_matches('/') == query);
        let mut hits: Vec<Hit> = scored.into_iter().map(|(_, i)| Hit::Item(i)).collect();
        if !exact {
            hits.push(Hit::Create);
        }
        hits
    }

    pub(super) fn selected(&self) -> Option<Hit> {
        self.hits().get(self.sel).copied()
    }
}

/// Where a typed path points: `~/x` is in the home folder, and a relative path is in `root`.
pub(super) fn resolve(typed: &str, root: &Path, home: Option<&Path>) -> PathBuf {
    let typed = typed.trim();
    match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if typed == "~" => home.map_or(PathBuf::from(typed), Path::to_path_buf),
        _ => root.join(typed),
    }
}

/// Split the arguments into the folder to open, if there is one, and the files.
pub(super) fn split_args(args: Vec<PathBuf>) -> (Option<PathBuf>, Vec<PathBuf>) {
    let (dirs, files): (Vec<_>, Vec<_>) = args.into_iter().partition(|p| p.is_dir());
    (dirs.into_iter().next(), files)
}

pub(super) fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// For example `Friday 25 Dec`. The weekday counts from Sunday = 0. The month counts from 0.
pub(super) fn date_text(weekday: u32, day: u32, month: u32) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {day} {}", DAYS[weekday as usize % 7], MONTHS[month as usize % 12])
}

/// The local hour, weekday, day and month.
#[cfg(unix)]
fn local_time() -> (u32, u32, u32, u32) {
    // SAFETY: `localtime_r` writes only into the `tm` that we own. `time` accepts a null pointer.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    (tm.tm_hour as u32, tm.tm_wday as u32, tm.tm_mday as u32, tm.tm_mon as u32)
}

#[cfg(not(unix))]
fn local_time() -> (u32, u32, u32, u32) {
    (12, 0, 1, 0)
}

impl App {
    pub(super) fn show_start(&mut self, session: Option<Session>, first_start: bool) {
        let folder = list_dir(&self.root);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut start = Start::new(session, &recent::load(), &folder, home.as_deref(), &self.root, first_start);
        start.name = user_name(self.cfg.name.as_deref());
        self.start = Some(start);
    }

    /// Handle a key while the start menu shows. It returns false for a key that is not for the menu.
    /// That key closes the menu, and the editor handles it.
    pub(super) fn start_key(&mut self, k: KeyEvent) -> bool {
        let Some(start) = &mut self.start else { return false };
        if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || matches!(k.code, KeyCode::F(_)) {
            self.start = None;
            return false;
        }
        match k.code {
            KeyCode::Esc => self.start = None,
            KeyCode::Up => start.sel = start.sel.saturating_sub(1),
            KeyCode::Down => start.sel = (start.sel + 1).min(start.hits().len().saturating_sub(1)),
            KeyCode::Enter => self.start_choose(),
            KeyCode::Left if start.query.is_empty() => {
                start.up();
            }
            KeyCode::Right if start.query.is_empty() => {
                if let Some(Hit::Item(i)) = start.selected()
                    && let Target::Dir(path) = &start.items[i].target
                {
                    let path = path.clone();
                    start.browse(&path);
                }
            }
            KeyCode::Backspace if start.query.is_empty() => {
                start.up();
            }
            KeyCode::Backspace => {
                start.query.pop();
                start.sel = 0;
            }
            KeyCode::Char(c) => {
                start.query.push(c);
                start.sel = 0;
            }
            _ => {}
        }
        true
    }

    pub(super) fn start_choose(&mut self) {
        let Some(start) = &mut self.start else { return };
        match start.selected() {
            Some(Hit::Item(i)) => match &start.items[i].target {
                Target::Tutorial => {
                    self.start = None;
                    self.open_tutorial();
                }
                Target::Project(path) => {
                    self.switch_to = Some(path.clone());
                    self.start = None;
                    self.quit = true;
                }
                Target::Session => {
                    let session = start.session.take();
                    self.start = None;
                    if let Some(s) = session {
                        self.restore(&s);
                    }
                }
                Target::File(path) => {
                    let path = path.clone();
                    self.start = None;
                    self.open_file(path);
                }
                Target::Dir(path) => {
                    // A folder is a project.
                    self.switch_to = Some(path.clone());
                    self.start = None;
                    self.quit = true;
                }
            },
            Some(Hit::Create) => {
                let typed = start.query.clone();
                let home = std::env::var_os("HOME").map(PathBuf::from);
                let path = resolve(&typed, &self.root, home.as_deref());
                if path.is_dir() {
                    self.start = None;
                    if path.starts_with(&self.root) {
                        self.reveal(&path);
                    } else {
                        self.switch_to = Some(path);
                        self.quit = true;
                    }
                } else if path.is_file() {
                    self.start = None;
                    self.open_file(path);
                } else {
                    self.start = None;
                    let bar = create::NameBar { dir: self.root.clone(), text: typed, folder: false };
                    self.create_entry(bar);
                }
            }
            None => {}
        }
    }

    /// Show a folder of the project in the sidebar, open.
    fn reveal(&mut self, dir: &Path) {
        self.sidebar = true;
        self.focus = Focus::Sidebar;
        if let Some(i) = self.tree.iter().position(|n| n.path == dir) {
            self.sel = i;
            if !self.tree[i].open {
                self.activate(i);
            }
        }
    }

    /// The Git mark of a file or folder: a symbol and its colour.
    fn git_mark(&self, path: &Path) -> Option<(char, Color)> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let t = &self.cfg.theme;
        let status = match self.git_status.get(rel) {
            Some(&c) => c,
            None => {
                // A folder is new if all that changed inside it is new.
                let inside: Vec<char> = self.git_status.iter().filter(|(k, _)| k.starts_with(rel)).map(|(_, &c)| c).collect();
                if inside.is_empty() {
                    return None;
                }
                if inside.iter().all(|c| matches!(c, '?' | 'A')) { '?' } else { 'M' }
            }
        };
        Some(match status {
            '?' | 'A' => ('+', t.git_added),
            'D' => ('−', t.git_deleted),
            _ => ('●', t.git_modified),
        })
    }

    pub(super) fn draw_start(&mut self, f: &mut Frame) {
        let area = f.area();
        let Some(start) = &self.start else { return };
        let t = &self.cfg.theme;
        let (dim, bold) = (Style::new().fg(t.gutter), Style::new().add_modifier(Modifier::BOLD));
        let (hour, weekday, day, month) = local_time();
        let greeting = match &start.name {
            Some(name) => format!("{}, {name}", greeting(hour)),
            None => greeting(hour).to_string(),
        };
        let query = if start.query.is_empty() {
            Span::styled("Search, or type a path or a new file name", dim)
        } else {
            Span::raw(start.query.clone())
        };
        let head = vec![
            Line::styled(format!("  {greeting}"), bold),
            Line::styled(format!("  {}  ·  {}", date_text(weekday, day, month), short(&start.dir, std::env::var_os("HOME").map(PathBuf::from).as_deref())), dim),
            Line::raw(""),
            Line::from(vec![Span::styled("▏ ", Style::new().fg(t.accent)), query]),
            Line::raw(""),
        ];
        let top = head.len() as u16;
        // The widest row decides the width of the block. Leave room for the Git mark.
        let hits = start.hits();
        let widest = hits
            .iter()
            .map(|h| match h {
                Hit::Item(i) => 2 + start.items[*i].label.width() + if start.items[*i].detail.is_empty() { 0 } else { 2 + start.items[*i].detail.width() },
                Hit::Create => 11 + start.query.trim().width(),
            })
            .max()
            .unwrap_or(0);
        let width = (widest + 8).clamp(56, 90).min(area.width.saturating_sub(4) as usize);
        let mut list: Vec<Line> = vec![];
        let mut rows: Vec<(usize, Hit)> = vec![]; // list line, row
        let mut section = None;
        for (n, hit) in hits.into_iter().enumerate() {
            let (name, kind) = match hit {
                Hit::Item(i) if !start.items[i].in_folder => ("Recent", 0),
                Hit::Item(_) => ("In this folder", 1),
                Hit::Create => ("Create", 2),
            };
            if section != Some(kind) {
                if section.is_some() {
                    list.push(Line::raw(""));
                }
                list.push(Line::styled(format!("  {name}"), dim));
                section = Some(kind);
            }
            let selected = n == start.sel;
            let label_style = if selected { bold } else { Style::new() };
            let mut spans = vec![Span::styled(if selected { "› " } else { "  " }, bold)];
            match hit {
                Hit::Item(i) => {
                    let item = &start.items[i];
                    let style = if matches!(item.target, Target::Dir(_)) { label_style.fg(t.dir) } else { label_style };
                    spans.push(Span::styled(item.label.clone(), style));
                    if !item.detail.is_empty() {
                        spans.push(Span::styled(format!("  {}", item.detail), dim));
                    }
                    let used = 2 + item.label.width() + if item.detail.is_empty() { 0 } else { 2 + item.detail.width() };
                    let path = match &item.target {
                        Target::File(p) | Target::Dir(p) => Some(p.as_path()),
                        Target::Session | Target::Tutorial | Target::Project(_) => None,
                    };
                    if let Some((symbol, color)) = path.and_then(|p| self.git_mark(p)) {
                        spans.push(Span::raw(" ".repeat(width.saturating_sub(used + 1))));
                        spans.push(Span::styled(symbol.to_string(), Style::new().fg(color)));
                    }
                }
                Hit::Create => spans.push(Span::styled(format!("New file {}", start.query.trim()), label_style)),
            }
            rows.push((list.len(), hit));
            list.push(Line::from(spans));
        }
        // The block sits in the upper part of the screen. The last row is for the keys.
        let room_total = area.height.saturating_sub(1);
        let block = centred(Rect::new(area.x, area.y, area.width, room_total), width as u16, top + list.len() as u16);
        let room = block.height.saturating_sub(top) as usize;
        let sel_line = rows.get(start.sel).map_or(0, |r| r.0);
        let offset = (sel_line + 1).saturating_sub(room);
        f.render_widget(Paragraph::new(head), Rect::new(block.x, block.y, block.width, top.min(block.height)));
        let list_area = Rect::new(block.x, block.y + top.min(block.height), block.width, room as u16);
        f.render_widget(Paragraph::new(list).scroll((offset as u16, 0)), list_area);
        let keys = [("↑↓", "move"), ("→", "into"), ("←", "back"), ("enter", "open"), ("esc", "editor"), ("^K", "commands"), ("^Q", "quit")];
        let mut hint: Vec<Span> = vec![];
        for (i, (key, what)) in keys.iter().enumerate() {
            if i > 0 {
                hint.push(Span::raw("   "));
            }
            hint.push(Span::styled(*key, bold));
            hint.push(Span::styled(format!(" {what}"), dim));
        }
        let hint_width: usize = keys.iter().map(|(k, w)| k.width() + 1 + w.width()).sum::<usize>() + 3 * (keys.len() - 1);
        let hx = area.x + (area.width.saturating_sub(hint_width as u16)) / 2;
        f.render_widget(Paragraph::new(Line::from(hint)), Rect::new(hx, area.bottom().saturating_sub(1), area.width.saturating_sub(hx - area.x), 1));
        f.set_cursor_position(Position::new(block.x + 2 + start.query.width() as u16, block.y + 3));
        // Where the rows are, for the mouse.
        self.start_rows = rows
            .into_iter()
            .filter(|(line, _)| *line >= offset && *line - offset < room)
            .map(|(line, hit)| (list_area.y + (line - offset) as u16, hit))
            .collect();
    }
}

/// A block of `width` x `height`, in the middle of `area` and in its upper third.
pub(super) fn centred(area: Rect, width: u16, height: u16) -> Rect {
    let (w, h) = (width.min(area.width), height.min(area.height));
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 3, w, h)
}

/// The first name in the `[user]` section of a Git config file.
pub(super) fn first_name(config: &str) -> Option<String> {
    let mut in_user = false;
    for line in config.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[') {
            in_user = section.trim_end_matches(']').trim().eq_ignore_ascii_case("user");
        } else if in_user && let Some((key, value)) = line.split_once('=') && key.trim() == "name" {
            return value.trim().trim_matches('"').split_whitespace().next().map(str::to_string);
        }
    }
    None
}

/// The name for the greeting: the config file first, then the Git config.
fn user_name(configured: Option<&str>) -> Option<String> {
    if let Some(name) = configured {
        return Some(name.to_string());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    [home.join(".gitconfig"), xdg.join("git").join("config")]
        .iter()
        .find_map(|file| std::fs::read_to_string(file).ok().and_then(|text| first_name(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn folder(root: &Path) -> Vec<(PathBuf, bool)> {
        vec![(root.join("src"), true), (root.join("README.md"), false)]
    }

    #[test]
    fn the_rows_are_the_session_then_recent_folders_then_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (root, proj, gone) = (dir.path().join("here"), dir.path().join("proj"), dir.path().join("gone"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&proj).unwrap();
        let session = Session { files: vec![], active: 0 };
        // The folder that is open now is not a recent folder. A folder that is gone is not shown.
        let recent = [gone, root.clone(), proj.clone()];
        let s = Start::new(Some(session), &recent, &folder(&root), Some(dir.path()), &root, false);
        let labels: Vec<&str> = s.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Continue where you stopped", "proj", "src/", "README.md"]);
        assert_eq!(s.items[1].detail, "~");
        assert!(!s.items[1].in_folder && s.items[2].in_folder);
        assert!(matches!(&s.items[1].target, Target::Project(p) if *p == proj));
    }

    #[test]
    fn a_first_start_offers_the_tour_as_the_first_row() {
        let s = Start::new(None, &[], &folder(Path::new("/p")), None, Path::new("/p"), true);
        assert_eq!(s.items[0].label, "Take the tour");
        assert!(matches!(s.items[0].target, Target::Tutorial));
        assert!(!s.items[0].in_folder);
        let later = Start::new(None, &[], &folder(Path::new("/p")), None, Path::new("/p"), false);
        assert!(later.items.iter().all(|i| !matches!(i.target, Target::Tutorial)));
    }

    #[test]
    fn without_a_session_there_is_no_continue_row() {
        let s = Start::new(None, &[], &folder(Path::new("/p")), None, Path::new("/p"), false);
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.hits(), [Hit::Item(0), Hit::Item(1)]);
    }

    #[test]
    fn a_query_filters_and_offers_a_new_file() {
        let mut s = Start::new(None, &[], &folder(Path::new("/p")), None, Path::new("/p"), false);
        s.query = "read".into();
        assert_eq!(s.hits(), [Hit::Item(1), Hit::Create]);
        s.query = "README.md".into();
        assert_eq!(s.hits(), [Hit::Item(1)]); // the name exists: no new file
        s.query = "zzz".into();
        assert_eq!(s.hits(), [Hit::Create]);
    }

    #[test]
    fn home_is_a_tilde() {
        let home = Path::new("/home/u");
        assert_eq!(short(Path::new("/home/u/dev/x"), Some(home)), "~/dev/x");
        assert_eq!(short(Path::new("/home/u"), Some(home)), "~");
        assert_eq!(short(Path::new("/opt/x"), Some(home)), "/opt/x");
        assert_eq!(short(Path::new("/home/u/x"), None), "/home/u/x");
    }

    #[test]
    fn a_typed_path_is_resolved() {
        let (root, home) = (Path::new("/p"), Some(Path::new("/home/u")));
        assert_eq!(resolve("a/b.txt", root, home), PathBuf::from("/p/a/b.txt"));
        assert_eq!(resolve("~/n.md", root, home), PathBuf::from("/home/u/n.md"));
        assert_eq!(resolve("/etc/hosts", root, home), PathBuf::from("/etc/hosts"));
        assert_eq!(resolve("~", root, home), PathBuf::from("/home/u"));
    }

    #[test]
    fn a_folder_argument_is_split_from_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        fs::write(&file, "x").unwrap();
        let args = vec![file.clone(), dir.path().to_path_buf(), PathBuf::from("new.txt")];
        let (folder, files) = split_args(args);
        assert_eq!(folder, Some(dir.path().to_path_buf()));
        assert_eq!(files, [file, PathBuf::from("new.txt")]);
        assert_eq!(split_args(vec![]), (None, vec![]));
    }

    #[test]
    fn the_greeting_follows_the_hour() {
        assert_eq!(greeting(5), "Good morning");
        assert_eq!(greeting(11), "Good morning");
        assert_eq!(greeting(12), "Good afternoon");
        assert_eq!(greeting(17), "Good afternoon");
        assert_eq!(greeting(18), "Good evening");
        assert_eq!(greeting(2), "Good evening");
        assert_eq!(date_text(5, 25, 11), "Friday 25 Dec");
    }

    #[test]
    fn the_first_name_comes_from_the_git_config() {
        let text = "[core]\n\tname = wrong\n[user]\n\temail = a@b.c\n\tname = Ana Maria\n[alias]\n\tname = no\n";
        assert_eq!(first_name(text), Some("Ana".to_string()));
        assert_eq!(first_name("[user]\nname = \"Ana Maria\"\n"), Some("Ana".to_string()));
        assert_eq!(first_name("[user]\nemail = x\n"), None);
        assert_eq!(first_name("[user]\nname =\n"), None);
    }

    #[test]
    fn the_block_is_centred_in_the_upper_part() {
        let area = Rect::new(0, 0, 100, 40);
        let r = centred(area, 60, 20);
        assert_eq!((r.x, r.width, r.height), (20, 60, 20));
        assert!(r.y >= 1 && r.y <= 10, "{}", r.y);
        let small = centred(Rect::new(0, 0, 30, 10), 60, 20);
        assert_eq!((small.x, small.width, small.height, small.y), (0, 30, 10, 0));
    }

    #[test]
    fn a_folder_lists_its_entries_with_folders_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("b/.git")).unwrap();
        fs::create_dir_all(dir.path().join("a")).unwrap();
        fs::create_dir_all(dir.path().join("target")).unwrap();
        fs::create_dir_all(dir.path().join(".hidden")).unwrap();
        fs::write(dir.path().join("z.txt"), "").unwrap();
        let rows = list_dir(dir.path());
        let names: Vec<_> = rows.iter().map(|(p, d)| (p.file_name().unwrap().to_string_lossy().into_owned(), *d)).collect();
        assert_eq!(names, [("a".into(), true), ("b".into(), true), ("z.txt".into(), false)]);
    }

    #[test]
    fn browsing_goes_into_a_folder_and_back() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/inner")).unwrap();
        let mut s = Start::new(None, &[], &list_dir(dir.path()), None, dir.path(), false);
        s.dir = dir.path().to_path_buf();
        s.browse(&dir.path().join("a"));
        assert_eq!(s.dir, dir.path().join("a"));
        assert!(s.items.iter().any(|i| i.label == "inner/"));
        assert!(s.up());
        assert_eq!(s.dir, dir.path());
    }

    #[test]
    fn a_folder_with_git_is_marked_as_a_project() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("p/.git")).unwrap();
        let s = Start::new(None, &[], &list_dir(dir.path()), None, dir.path(), false);
        assert_eq!(s.items[0].detail, "git");
    }
}
