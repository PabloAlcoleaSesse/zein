use modeless_core::Buffer;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::{
        execute,
        event::{
            self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
            KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        },
    },
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const SIDEBAR_WIDTH: u16 = 28;
const TAB: &str = "    ";

struct Doc {
    buf: Buffer,
    sx: usize, // first visible column
    sy: usize, // first visible line
}

impl Doc {
    fn new(buf: Buffer) -> Self {
        Self { buf, sx: 0, sy: 0 }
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
    focus: Focus,
    msg: String,
    confirm: bool, // a destructive key waits for a second press
    quit: bool,
    // Layout of the last frame. The mouse handler uses it.
    tab_hits: Vec<(u16, u16)>,
    side_area: Rect,
    side_off: usize,
    edit_area: Rect,
    gutter: u16,
}

impl App {
    fn new(files: Vec<PathBuf>) -> Self {
        let mut app = Self {
            docs: vec![],
            active: 0,
            tree: list_dir(&std::env::current_dir().unwrap_or_default(), 0),
            sel: 0,
            sidebar: true,
            focus: Focus::Editor,
            msg: String::new(),
            confirm: false,
            quit: false,
            tab_hits: vec![],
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

    fn doc(&mut self) -> &mut Doc {
        &mut self.docs[self.active]
    }

    // ----- actions -----

    fn open_file(&mut self, path: PathBuf) {
        if let Some(i) = self.docs.iter().position(|d| d.buf.path.as_deref() == Some(&path)) {
            self.active = i;
            return;
        }
        match Buffer::open(&path) {
            Ok(buf) => {
                // An empty, unsaved "untitled" tab gives way to the new file.
                if self.docs.len() == 1 && self.docs[0].buf.path.is_none() && !self.docs[0].buf.is_dirty() {
                    self.docs.clear();
                }
                self.docs.push(Doc::new(buf));
                self.active = self.docs.len() - 1;
                self.focus = Focus::Editor;
            }
            Err(e) => self.msg = format!("Cannot open {}: {e}", path.display()),
        }
    }

    fn close_tab(&mut self, i: usize, armed: bool) {
        if self.docs[i].buf.is_dirty() && !armed {
            self.msg = "Unsaved changes. Press again to close.".into();
            self.confirm = true;
            return;
        }
        self.docs.remove(i);
        if self.docs.is_empty() {
            self.docs.push(Doc::new(Buffer::from_str("")));
        }
        self.active = self.active.min(self.docs.len() - 1);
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
        let h = self.edit_area.height as usize;
        let w = self.edit_area.width.saturating_sub(self.gutter) as usize;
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
            if c < d.sx {
                d.sx = c;
            } else if c >= d.sx + w {
                d.sx = c + 1 - w;
            }
        }
    }

    // ----- input -----

    fn on_key(&mut self, k: KeyEvent) {
        if k.kind != KeyEventKind::Press {
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let armed = std::mem::take(&mut self.confirm);
        self.msg.clear();

        if ctrl {
            match k.code {
                KeyCode::Char('q') => {
                    if self.docs.iter().any(|d| d.buf.is_dirty()) && !armed {
                        self.msg = "Unsaved changes. Press Ctrl+Q again to quit.".into();
                        self.confirm = true;
                    } else {
                        self.quit = true;
                    }
                    return;
                }
                KeyCode::Char('s') => {
                    if let Err(e) = self.doc().buf.save() {
                        self.msg = format!("Save failed: {e}");
                    } else {
                        self.msg = "Saved.".into();
                    }
                    return;
                }
                KeyCode::Char('w') => return self.close_tab(self.active, armed),
                KeyCode::Char('n') => {
                    self.docs.push(Doc::new(Buffer::from_str("")));
                    self.active = self.docs.len() - 1;
                    return;
                }
                KeyCode::Char('b') => {
                    self.sidebar = !self.sidebar;
                    self.focus = Focus::Editor;
                    return;
                }
                KeyCode::Char('e') => {
                    self.sidebar = true;
                    self.focus = if self.focus == Focus::Editor { Focus::Sidebar } else { Focus::Editor };
                    return;
                }
                KeyCode::PageUp => {
                    self.active = (self.active + self.docs.len() - 1) % self.docs.len();
                    return;
                }
                KeyCode::PageDown => {
                    self.active = (self.active + 1) % self.docs.len();
                    return;
                }
                _ => {}
            }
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
        let b = &mut self.doc().buf;
        match k.code {
            KeyCode::Char(c) if !ctrl && !alt => b.insert_str(c.encode_utf8(&mut [0; 4])),
            KeyCode::Enter => b.insert_str("\n"),
            KeyCode::Tab => b.insert_str(TAB),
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

    fn on_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        let armed = std::mem::take(&mut self.confirm);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if y == 0 {
                    let hit = self.tab_hits.iter().position(|&(s, e)| x >= s && x < e);
                    if let Some(i) = hit {
                        if x + 3 >= self.tab_hits[i].1 {
                            self.close_tab(i, armed);
                        } else {
                            self.active = i;
                        }
                    }
                } else if self.sidebar && self.side_area.contains((x, y).into()) {
                    self.focus = Focus::Sidebar;
                    let i = self.side_off + (y - self.side_area.y) as usize;
                    if i < self.tree.len() {
                        self.sel = i;
                        self.activate(i);
                    }
                } else if self.edit_area.contains((x, y).into()) {
                    self.focus = Focus::Editor;
                    self.place_cursor(x, y, false);
                }
            }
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
        let d = self.doc();
        let line = d.sy + y.saturating_sub(a.y) as usize;
        let col = d.sx + x.saturating_sub(a.x + g) as usize;
        d.buf.set_cursor_at(line, col, select);
        self.follow_cursor();
    }

    // ----- drawing -----

    fn draw(&mut self, f: &mut Frame) {
        let [tabs, body, status] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
        let (side, edit) = if self.sidebar {
            let [s, e] = Layout::horizontal([Constraint::Length(SIDEBAR_WIDTH), Constraint::Min(1)]).areas(body);
            (s, e)
        } else {
            (Rect::default(), body)
        };

        let digits = self.docs[self.active].buf.line_count().to_string().len();
        self.gutter = (digits as u16 + 2).max(4);
        self.edit_area = edit; // includes the gutter

        self.draw_tabs(f, tabs);
        if self.sidebar {
            self.draw_sidebar(f, side);
        }
        self.draw_editor(f, edit);
        self.draw_status(f, status);
    }

    fn draw_tabs(&mut self, f: &mut Frame, area: Rect) {
        self.tab_hits.clear();
        let mut spans = vec![];
        let mut x = area.x;
        for (i, d) in self.docs.iter().enumerate() {
            let label = format!(" {}{} ✕ ", d.name(), if d.buf.is_dirty() { "*" } else { "" });
            let w = label.chars().count() as u16;
            self.tab_hits.push((x, x + w));
            x += w;
            let style = if i == self.active {
                Style::new().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(Color::Gray)
            };
            spans.push(Span::styled(label, style));
        }
        f.render_widget(Paragraph::new(Line::from(spans)).style(Style::new().bg(Color::Rgb(30, 30, 30))), area);
    }

    fn draw_sidebar(&mut self, f: &mut Frame, area: Rect) {
        let block = Block::new().borders(Borders::RIGHT).border_style(Style::new().fg(Color::DarkGray));
        let inner = block.inner(area);
        f.render_widget(block, area);
        self.side_area = inner;
        let h = inner.height as usize;
        self.side_off = self.sel.saturating_sub(h.saturating_sub(1));
        let lines: Vec<Line> = self
            .tree
            .iter()
            .enumerate()
            .skip(self.side_off)
            .take(h)
            .map(|(i, n)| {
                let mark = if !n.dir { "  " } else if n.open { "▾ " } else { "▸ " };
                let name = n.path.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned());
                let mut style = if n.dir { Style::new().fg(Color::Blue) } else { Style::new() };
                if i == self.sel {
                    style = if self.focus == Focus::Sidebar {
                        style.add_modifier(Modifier::REVERSED)
                    } else {
                        style.bg(Color::Rgb(50, 50, 50))
                    };
                }
                Line::styled(format!("{}{mark}{name}", "  ".repeat(n.depth)), style)
            })
            .collect();
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn draw_editor(&mut self, f: &mut Frame, area: Rect) {
        let g = self.gutter;
        let text_w = area.width.saturating_sub(g) as usize;
        let d = &self.docs[self.active];
        let sel = d.buf.selection();
        let sel_style = Style::new().bg(Color::Rgb(60, 70, 110));
        let mut lines = Vec::with_capacity(area.height as usize);
        for row in 0..area.height as usize {
            let ln = d.sy + row;
            if ln >= d.buf.line_count() {
                break;
            }
            let start = d.buf.line_start(ln);
            let chars: Vec<char> = d.buf.line_text(ln).chars().skip(d.sx).take(text_w).collect();
            let rel = |p: usize| p.saturating_sub(start + d.sx).min(chars.len());
            let (a, b) = sel.map_or((0, 0), |(s, e)| (rel(s), rel(e)));
            let s = |r: &[char]| r.iter().collect::<String>();
            lines.push(Line::from(vec![
                Span::styled(format!("{:>w$} ", ln + 1, w = g as usize - 1), Style::new().fg(Color::DarkGray)),
                Span::raw(s(&chars[..a])),
                Span::styled(s(&chars[a..b]), sel_style),
                Span::raw(s(&chars[b..])),
            ]));
        }
        f.render_widget(Paragraph::new(lines), area);

        let (l, c) = d.buf.line_col();
        if self.focus == Focus::Editor && l >= d.sy && c >= d.sx && l - d.sy < area.height as usize && c - d.sx < text_w {
            f.set_cursor_position((area.x + g + (c - d.sx) as u16, area.y + (l - d.sy) as u16));
        }
    }

    fn draw_status(&self, f: &mut Frame, area: Rect) {
        let d = &self.docs[self.active];
        let (l, c) = d.buf.line_col();
        let lang = match d.buf.path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()) {
            Some("rs") => "Rust",
            Some("py") => "Python",
            Some("lua") => "Lua",
            Some("md") => "Markdown",
            Some("toml") => "TOML",
            Some("js") => "JavaScript",
            _ => "Plain Text",
        };
        let file = d.buf.path.as_ref().map_or("untitled".into(), |p| p.display().to_string());
        let left = if self.msg.is_empty() { format!(" {file}") } else { format!(" {file} — {}", self.msg) };
        let right = format!("Ln {}, Col {}  UTF-8  {lang}  LSP: off ", l + 1, c + 1);
        let pad = (area.width as usize).saturating_sub(left.chars().count() + right.chars().count());
        let style = Style::new().fg(Color::Black).bg(Color::Gray);
        f.render_widget(Paragraph::new(format!("{left}{}{right}", " ".repeat(pad))).style(style), area);
    }
}

fn run(term: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    while !app.quit {
        term.draw(|f| app.draw(f))?;
        loop {
            match event::read()? {
                Event::Mouse(m) if m.kind == MouseEventKind::Moved => continue, // no redraw
                Event::Key(k) => app.on_key(k),
                Event::Mouse(m) => app.on_mouse(m),
                _ => {}
            }
            break;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut app = App::new(std::env::args_os().skip(1).map(PathBuf::from).collect());
    let mut term = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture)?;
    let res = run(&mut term, &mut app);
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    res
}
