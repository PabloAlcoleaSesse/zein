use super::{App, Focus, git, icons, keys::Cmd, width};
use ratatui::{Frame, layout::{Constraint, Layout, Rect}, style::{Color, Modifier, Style}, text::{Line, Span}, widgets::{Block, Borders, Paragraph}};
use zen_lsp::Severity;
use std::path::{Component, Path};
use unicode_width::UnicodeWidthStr;

const MIN_SIDEBAR: u16 = 10;

/// The text of a tab. Only the active tab has a close mark. A changed file shows a dot.
pub(super) fn tab_label(name: &str, dirty: bool, active: bool) -> String {
    let tail = match (dirty, active) {
        (true, _) => " ●",
        (false, true) => " ✕",
        (false, false) => "",
    };
    format!("  {name}{tail}  ")
}

/// The folders and the file name of `path`, from the project folder. An unsaved tab is `untitled`.
pub(super) fn breadcrumb(path: Option<&Path>, root: &Path) -> Vec<String> {
    let Some(path) = path else { return vec!["untitled".into()] };
    let full = if path.is_absolute() { path.to_path_buf() } else { root.join(path) };
    let relative = full.strip_prefix(root).unwrap_or(&full);
    relative
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// Cut `text` to `cells` columns. A cut name ends with `…`.
pub(super) fn ellipsis(text: &str, cells: usize) -> String {
    if text.width() <= cells {
        return text.to_string();
    }
    if cells == 0 {
        return String::new();
    }
    format!("{}…", width::crop(text, cells - 1))
}

/// Folders that the build or the language tools make. The sidebar dims them.
pub(super) fn is_ignored(name: &str) -> bool {
    matches!(name, "target" | "node_modules" | "__pycache__" | ".git" | "dist" | "build" | ".venv" | ".mypy_cache" | ".pytest_cache")
}

/// The thumb of the scrollbar: its first row and its size, for `total` lines, `rows` rows and the first line `top`.
pub(super) fn thumb(total: usize, rows: usize, top: usize) -> Option<(usize, usize)> {
    if rows == 0 || total <= rows {
        return None;
    }
    let size = (rows * rows / total).max(1);
    let at = top.min(total - rows) * (rows - size) / (total - rows);
    Some((at, size))
}

/// The columns of a line where an indent guide shows: the multiples of `tab` inside spaces of the indent.
pub(super) fn guide_columns(line: &str, tab: usize) -> Vec<usize> {
    let lead = line.chars().take_while(|&c| c == ' ').count();
    if tab == 0 || line.chars().nth(lead).is_none_or(|c| c == '\t') {
        return vec![];
    }
    (1..).map(|n| n * tab).take_while(|&c| c < lead).collect()
}

pub(super) fn project_name(root: &Path) -> String {
    root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Split the body into the sidebar and the editor. A hidden sidebar has no width.
pub(super) fn split_body(body: Rect, shown: bool, right: bool, width: u16) -> (Rect, Rect) {
    if !shown {
        return (Rect::default(), body);
    }
    if right {
        let [e, s] = Layout::horizontal([Constraint::Min(1), Constraint::Length(width)]).areas(body);
        (s, e)
    } else {
        let [s, e] = Layout::horizontal([Constraint::Length(width), Constraint::Min(1)]).areas(body);
        (s, e)
    }
}

/// The sidebar is at least 10 columns wide and at most half of the body.
pub(super) fn clamp_sidebar(width: u16, total: u16) -> u16 {
    width.clamp(MIN_SIDEBAR, (total / 2).max(MIN_SIDEBAR))
}

/// The width that a drag of the border to column `x` gives.
pub(super) fn drag_width(body: Rect, right: bool, x: u16) -> u16 {
    let width = if right { body.right().saturating_sub(x) } else { x.saturating_sub(body.x) + 1 };
    clamp_sidebar(width, body.width)
}

impl App {
    pub(super) fn draw(&mut self, f: &mut Frame) {
        if self.start.is_some() {
            self.draw_start(f);
            self.draw_overlay(f, f.area());
            self.paint_base(f);
            return;
        }
        let [top, tabs, body, status] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
        self.body = body;
        self.side_width = clamp_sidebar(self.side_width, body.width);
        let (side, column) = split_body(body, self.sidebar, self.cfg.sidebar_right, self.side_width);
        // The path of the file is above the text. A very low window has no room for it.
        let (crumbs, edit) = if column.height >= 6 {
            let [c, e] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(column);
            (Some(c), e)
        } else {
            (None, column)
        };

        // The tabs sit above the editor. The column of the sidebar goes up to the tab row.
        let tab_row = Rect::new(column.x, tabs.y, column.width, 1);
        let side = Rect::new(side.x, tabs.y, side.width, side.height + 1);
        self.draw_top(f, top);
        self.draw_tabs(f, tab_row);
        if let Some(crumbs) = crumbs {
            self.draw_crumbs(f, crumbs);
        }
        if self.sidebar {
            self.draw_sidebar(f, side);
        }
        // Panes side by side, with a line between them.
        let n = self.panes.len();
        let mut parts = vec![];
        for i in 0..n {
            if i > 0 {
                parts.push(Constraint::Length(1));
            }
            parts.push(Constraint::Fill(1));
        }
        let cells = Layout::horizontal(parts).split(edit);
        self.pane_rects = (0..n).map(|i| cells[i * 2]).collect();
        for i in 0..n {
            if i > 0 {
                let bar = Rect::new(cells[i * 2 - 1].x, edit.y, 1, edit.height);
                let line = Paragraph::new(vec![Line::raw("│"); edit.height as usize]).style(Style::new().fg(self.cfg.theme.gutter));
                f.render_widget(line, bar);
            }
            let (di, sx, sy) = if i == self.pane {
                let d = &self.docs[self.active];
                (self.active, d.sx, d.sy)
            } else {
                (self.panes[i].doc, self.panes[i].sx, self.panes[i].sy)
            };
            self.draw_editor(f, i, di, sx, sy);
        }
        if self.is_blank() {
            self.draw_welcome(f, edit);
        }
        self.draw_status(f, status);
        self.draw_overlay(f, edit);
        self.paint_base(f);
    }

    /// Give the cells that have no colour the colours of the theme. The `terminal` theme has none.
    fn paint_base(&self, f: &mut Frame) {
        let t = &self.cfg.theme;
        if t.bg == Color::Reset && t.fg == Color::Reset {
            return;
        }
        for cell in f.buffer_mut().content.iter_mut() {
            if cell.bg == Color::Reset {
                cell.bg = t.bg;
            }
            if cell.fg == Color::Reset {
                cell.fg = t.fg;
            }
        }
    }

    fn draw_tabs(&mut self, f: &mut Frame, area: Rect) {
        self.tab_hits.clear();
        let t = &self.cfg.theme;
        let mut spans = vec![];
        let mut x = area.x;
        for (i, d) in self.docs.iter().enumerate() {
            let active = i == self.active;
            let label = tab_label(&d.name(), d.buf.is_dirty(), active);
            let w = label.width().min(u16::MAX as usize) as u16;
            let end = x.saturating_add(w);
            self.tab_hits.push((x, end));
            x = end;
            let hot = self.hover.1 == 1 && self.hover.0 >= self.tab_hits[i].0 && self.hover.0 < self.tab_hits[i].1;
            let style = if active {
                Style::new().fg(t.tab_active_fg).bg(t.tab_active_bg).add_modifier(Modifier::BOLD)
            } else if hot {
                Style::new().fg(t.accent)
            } else {
                Style::new().fg(t.gutter)
            };
            spans.push(Span::styled(label, style));
        }
        f.render_widget(Paragraph::new(Line::from(spans)).style(Style::new().bg(t.bar_bg)), area);
    }

    /// The top bar: the project at the left and the buttons at the right.
    fn draw_top(&mut self, f: &mut Frame, area: Rect) {
        let t = &self.cfg.theme;
        let file = self.docs[self.active].buf.path.clone();
        let label = match self.target.clone().or_else(|| icons::targets(file.as_deref(), &self.root).into_iter().next()) {
            Some(target) => target.label,
            None => "no target".into(),
        };
        let label = if label.width() > 24 { format!("{}…", label.chars().take(23).collect::<String>()) } else { label };
        let buttons = [
            (format!(" {} ", icons::PLAY), Cmd::Run, t.git_added),
            (format!("{label} ▾ "), Cmd::RunTarget, t.gutter),
            (format!("  {} ", icons::SEARCH), Cmd::Search, t.gutter),
            (format!(" {} ", icons::COMMANDS), Cmd::Palette, t.gutter),
            (format!(" {} ", icons::SETTINGS), Cmd::Settings, t.gutter),
            (format!(" {} ", icons::CLOSE), Cmd::Quit, t.error),
        ];
        let total: u16 = buttons.iter().map(|b| b.0.width() as u16).sum();
        let mut x = area.right().saturating_sub(total);
        self.top_hits.clear();
        let name = format!(" {}{}", if self.cfg.icons { format!("{} ", icons::FOLDER_OPEN) } else { String::new() }, project_name(&self.root));
        let mut spans = vec![Span::styled(name.clone(), Style::new().add_modifier(Modifier::BOLD))];
        spans.push(Span::raw(" ".repeat((x.saturating_sub(area.x) as usize).saturating_sub(name.width()))));
        for (text, cmd, color) in buttons {
            let w = text.width() as u16;
            self.top_hits.push((x, x + w, cmd));
            let hot = self.hover.1 == 0 && self.hover.0 >= x && self.hover.0 < x + w;
            let style = if hot { Style::new().fg(t.accent).add_modifier(Modifier::BOLD) } else { Style::new().fg(color) };
            spans.push(Span::styled(text, style));
            x += w;
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    /// True if the only tab is an empty file that has no name.
    fn is_blank(&self) -> bool {
        self.docs.len() == 1 && self.docs[0].buf.path.is_none() && !self.docs[0].buf.is_dirty() && self.docs[0].buf.len_chars() == 0
    }

    /// What the editor shows when no file is open: the project and the main keys.
    fn draw_welcome(&self, f: &mut Frame, area: Rect) {
        f.render_widget(ratatui::widgets::Clear, area);
        let t = &self.cfg.theme;
        let (dim, bold) = (Style::new().fg(t.gutter), Style::new().add_modifier(Modifier::BOLD));
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let mut lines = vec![
            Line::styled(project_name(&self.root), bold.fg(t.accent)),
            Line::styled(super::start::short(&self.root, home.as_deref()), dim),
            Line::raw(""),
        ];
        let keys = [
            ("Open a file", "Ctrl+P"),
            ("Search in the project", "Ctrl+T"),
            ("New file", "Alt+N"),
            ("Command palette", "Ctrl+K"),
            ("Run", "F5"),
            ("Choose the run target", "Shift+F5"),
            ("Quit", "Ctrl+Q"),
        ];
        for (what, key) in keys {
            lines.push(Line::from(vec![Span::raw(format!("{what:<24}")), Span::styled(key, dim)]));
        }
        // The path is the longest line. A line that does not fit is cut, and the keys still show.
        let keys_width = lines[3..].iter().map(|l| l.width()).max().unwrap_or(0) as u16;
        let (w, h) = (keys_width.max(lines[0].width().min(area.width as usize) as u16).min(area.width), lines.len() as u16);
        if area.height < h {
            return;
        }
        let rect = Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 3, w, h);
        f.render_widget(Paragraph::new(lines), rect);
    }

    fn draw_crumbs(&self, f: &mut Frame, area: Rect) {
        let t = &self.cfg.theme;
        let d = &self.docs[self.active];
        let parts = breadcrumb(d.buf.path.as_deref(), &self.root);
        let mut spans = vec![Span::raw(" ")];
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" › ", Style::new().fg(t.gutter)));
            }
            let last = i + 1 == parts.len();
            spans.push(Span::styled(part.clone(), if last { Style::new() } else { Style::new().fg(t.gutter) }));
        }
        f.render_widget(Paragraph::new(Line::from(spans)).style(Style::new().bg(t.bar_bg)), area);
    }

    fn draw_sidebar(&mut self, f: &mut Frame, area: Rect) {
        // A theme with a sidebar background needs no line. A flat theme has a thin line.
        let layered = self.cfg.theme.side_bg != Color::Reset;
        let edge = if layered { Borders::NONE } else if self.cfg.sidebar_right { Borders::LEFT } else { Borders::RIGHT };
        let block = Block::new().borders(edge).border_style(Style::new().fg(self.cfg.theme.gutter)).style(Style::new().bg(self.cfg.theme.side_bg));
        let full = block.inner(area);
        f.render_widget(block, area);
        // The first row is the header. The files are below it.
        let header = Rect::new(full.x, full.y, full.width, 1.min(full.height));
        f.render_widget(Paragraph::new(Line::styled(" Files", Style::new().fg(self.cfg.theme.gutter))), header);
        let inner = Rect::new(full.x, full.y + header.height, full.width, full.height.saturating_sub(header.height));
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
                let mark = match (self.cfg.icons, n.dir, n.open) {
                    (true, true, true) => format!("{} ", icons::FOLDER_OPEN),
                    (true, true, false) => format!("{} ", icons::FOLDER),
                    (true, false, _) => format!("{} ", icons::file(&n.path.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned()))),
                    (false, false, _) => "  ".to_string(),
                    (false, true, true) => "▾ ".to_string(),
                    (false, true, false) => "▸ ".to_string(),
                };
                let name = n.path.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned());
                let theme = &self.cfg.theme;
                let mut style = if n.dir { Style::new().fg(theme.dir) } else { Style::new() };
                match n.path.strip_prefix(&self.root).ok().and_then(|p| self.git_status.get(p)) {
                    Some('?' | 'A') => style = style.fg(theme.git_added),
                    Some('D') => style = style.fg(theme.git_deleted),
                    Some(_) => style = style.fg(theme.git_modified),
                    None => {}
                }
                let row_y = self.side_area.y + (i - self.side_off) as u16;
                if self.hover.1 == row_y && self.side_area.contains(self.hover.into()) {
                    style = style.bg(self.cfg.theme.selection);
                }
                if is_ignored(&name) {
                    style = style.fg(theme.gutter);
                }
                if i == self.sel {
                    // The selection is bright only while the sidebar has the focus.
                    style = if self.focus == Focus::Sidebar { style.add_modifier(Modifier::REVERSED) } else { style.add_modifier(Modifier::BOLD) };
                }
                Line::styled(ellipsis(&format!(" {}{mark}{name}", "  ".repeat(n.depth)), inner.width as usize), style)
            })
            .collect();
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn draw_editor(&mut self, f: &mut Frame, pane: usize, di: usize, sx: usize, sy: usize) {
        let area = self.pane_rects[pane];
        let focused = pane == self.pane;
        let digits = self.docs[di].buf.line_count().to_string().len();
        let g = (digits as u16 + 4).max(6); // mark, digits, two spaces
        if focused {
            self.gutter = g;
            self.edit_area = area; // includes the gutter
        }
        let text_w = area.width.saturating_sub(g + 1) as usize; // the last column is the scrollbar
        let theme = &self.cfg.theme;
        let d = &self.docs[di];
        let (cur_line, sel) = d.buf.cursor_view(self.panes[pane].id);
        let tab = self.cfg.tab_size;
        let mut cursor_col = None;
        let mut lines = Vec::with_capacity(area.height as usize);
        for row in 0..area.height as usize {
            let ln = sy + row;
            if ln >= d.buf.line_count() {
                break;
            }
            let start = d.buf.line_start(ln);
            let full = d.buf.line_text(ln);
            if focused && ln == cur_line {
                cursor_col = Some(width::cell_at(&full, d.buf.line_col().1, tab));
            }
            let mut glyphs = width::visible(&full, sx..sx + text_w, tab);
            let mut styles = vec![Style::new(); glyphs.len()];
            // Indent guides: a faint line in the blank columns of the indent.
            for col in guide_columns(&full, tab) {
                if let Some(k) = glyphs.iter().position(|g| g.chars.start == col && g.text == " ") {
                    glyphs[k].text = std::borrow::Cow::Borrowed("│");
                    styles[k] = Style::new().fg(theme.gutter).add_modifier(Modifier::DIM);
                }
            }
            let visible = |a, b| {
                glyphs.partition_point(|g| g.chars.end <= a)..glyphs.partition_point(|g| g.chars.start < b)
            };
            for &(a, b, class) in d.hl.as_ref().and_then(|h| h.get(ln)).map_or(&[][..], |v| &v[..]) {
                if let Some(color) = theme.syntax(class) {
                    let mut st = Style::new().fg(color);
                    if class == zen_syntax::Class::Heading {
                        st = st.add_modifier(Modifier::BOLD);
                    }
                    styles[visible(a, b)].fill(st);
                }
            }
            let mut worst: Option<Severity> = None;
            for dg in d.diags.iter().filter(|g| g.line <= ln && ln <= g.end_line) {
                let from = if dg.line == ln { zen_lsp::char_col(&full, dg.col) } else { 0 };
                let to = if dg.end_line == ln { zen_lsp::char_col(&full, dg.end_col) } else { usize::MAX };
                let to = if to <= from { from + 1 } else { to };
                let color = match dg.severity {
                    Severity::Error => theme.error,
                    _ => theme.warning,
                };
                for style in &mut styles[visible(from, to)] {
                    *style = style.add_modifier(Modifier::UNDERLINED).underline_color(color);
                }
                worst = match (worst, dg.severity) {
                    (Some(Severity::Error), _) | (_, Severity::Error) => Some(Severity::Error),
                    _ => Some(dg.severity),
                };
            }
            if let Some((s, e)) = sel {
                for st in &mut styles[visible(s.saturating_sub(start), e.saturating_sub(start))] {
                    *st = st.bg(theme.selection);
                }
            }
            // The other cursors: a selection, or a caret that shows as a reversed cell.
            let mut caret_at_end = false;
            let line_len = full.chars().count();
            for &(s, e) in d.buf.extra_selections() {
                if s == e {
                    if s >= start && s <= start + line_len {
                        let range = visible(s - start, s - start + 1);
                        caret_at_end |= s - start == line_len;
                        for st in &mut styles[range] {
                            *st = st.add_modifier(Modifier::REVERSED);
                        }
                    }
                } else if e > start && s <= start + line_len {
                    for st in &mut styles[visible(s.saturating_sub(start), e.saturating_sub(start))] {
                        *st = st.bg(theme.selection);
                    }
                }
            }
            let num_color = match worst {
                Some(Severity::Error) => theme.error,
                Some(_) => theme.warning,
                None if ln == cur_line => theme.accent,
                None => theme.gutter,
            };
            let mut num_style = Style::new().fg(num_color);
            if ln == cur_line && focused {
                num_style = num_style.add_modifier(Modifier::BOLD);
            }
            let mark = match d.marks.get(&ln) {
                Some(git::Mark::Added) => Span::styled("▎", Style::new().fg(theme.git_added)),
                Some(git::Mark::Modified) => Span::styled("▎", Style::new().fg(theme.git_modified)),
                Some(git::Mark::Deleted) => Span::styled("▁", Style::new().fg(theme.git_deleted)),
                None => Span::raw(" "),
            };
            let mut spans = vec![mark, Span::styled(format!("{:>w$}  ", ln + 1, w = g as usize - 3), num_style)];
            let mut i = 0;
            while i < glyphs.len() {
                let mut j = i + 1;
                while j < glyphs.len() && styles[j] == styles[i] {
                    j += 1;
                }
                spans.push(Span::styled(glyphs[i..j].iter().map(|g| g.text.as_ref()).collect::<String>(), styles[i]));
                i = j;
            }
            if caret_at_end {
                spans.push(Span::styled(" ", Style::new().add_modifier(Modifier::REVERSED)));
            }
            let mut line = Line::from(spans);
            if focused && ln == cur_line && theme.line != Color::Reset {
                line = line.style(Style::new().bg(theme.line));
            }
            lines.push(line);
        }
        f.render_widget(Paragraph::new(lines), Rect::new(area.x, area.y, area.width.saturating_sub(1), area.height));
        if let Some((at, size)) = thumb(self.docs[di].buf.line_count(), area.height as usize, sy) {
            let bar = vec![Line::raw("┃"); size];
            f.render_widget(Paragraph::new(bar).style(Style::new().fg(self.cfg.theme.gutter)), Rect::new(area.right() - 1, area.y + at as u16, 1, size as u16));
        }

        if let Some(c) = cursor_col && self.focus == Focus::Editor && c >= sx && c - sx < text_w {
            f.set_cursor_position((area.x + g + (c - sx) as u16, area.y + (cur_line - sy) as u16));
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
        // A problem on the cursor line shows its message, if there is no other message.
        let problem = d.diags.iter().find(|g| g.line <= l && l <= g.end_line).and_then(|g| g.message.lines().next());
        let note = if self.msg.is_empty() { problem.unwrap_or("") } else { self.msg.as_str() };
        let lsp = d.lang().and_then(|l| self.servers.get(l.name())).map_or(String::new(), |s| format!("  {}", s.label()));
        let count = |sev: Severity| d.diags.iter().filter(|g| g.severity == sev).count();
        let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
        let branch = if self.branch.is_empty() {
            String::new()
        } else {
            let dirty = if self.git_status.is_empty() { "" } else { " *" };
            format!(" {}{}{dirty} ", if self.cfg.icons { "\u{e0a0} " } else { "" }, self.branch)
        };
        let plural = |n: usize, word: &str| if n == 1 { format!("{n} {word}") } else { format!("{n} {word}s") };
        let counts = format!(" {} · {} ", plural(errors, "error"), plural(warnings, "warning"));
        let right = format!("Ln {}, Col {}  {lang}{lsp} ", l + 1, c + 1);
        let hints = "Ctrl+K commands  Ctrl+P files  Ctrl+F find";
        let note_text = if note.is_empty() { String::new() } else { format!(" {note}") };
        let left_width = branch.width() + counts.width() + note_text.width();
        let free = (area.width as usize).saturating_sub(left_width + right.width());
        // Show the hints only if they fit with some space around them.
        let (mid, pad) = if note.is_empty() && free >= hints.len() + 4 {
            (hints, free - hints.len())
        } else {
            ("", free)
        };
        let (pre, post) = (pad / 2, pad - pad / 2);
        let t = &self.cfg.theme;
        let base = Style::new().fg(t.status_fg).bg(t.status_bg);
        let dim = Style::new().fg(t.gutter).bg(t.status_bg);
        let counts_style = if errors > 0 { Style::new().fg(t.error).bg(t.status_bg) } else if warnings > 0 { Style::new().fg(t.warning).bg(t.status_bg) } else { dim };
        let note_style = if errors > 0 && self.msg.is_empty() { Style::new().fg(t.error).bg(t.status_bg) } else { base };
        let line = Line::from(vec![
            Span::styled(branch, Style::new().fg(t.accent).bg(t.status_bg)),
            Span::styled(counts, counts_style),
            Span::styled(note_text, note_style),
            Span::styled(" ".repeat(pre), dim),
            Span::styled(mid, dim),
            Span::styled(" ".repeat(post), dim),
            Span::styled(right, dim),
        ]);
        f.render_widget(Paragraph::new(line).style(base), area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_takes_the_left_or_the_right_side() {
        let body = Rect::new(0, 1, 100, 20);
        let (side, edit) = split_body(body, true, false, 28);
        assert_eq!((side.x, side.width, edit.x, edit.width), (0, 28, 28, 72));
        let (side, edit) = split_body(body, true, true, 28);
        assert_eq!((side.x, side.width, edit.x, edit.width), (72, 28, 0, 72));
        let (side, edit) = split_body(body, false, true, 28);
        assert_eq!((side.width, edit), (0, body));
    }

    #[test]
    fn the_sidebar_width_has_limits() {
        assert_eq!(clamp_sidebar(3, 100), 10);
        assert_eq!(clamp_sidebar(90, 100), 50);
        assert_eq!(clamp_sidebar(30, 100), 30);
        assert_eq!(clamp_sidebar(30, 12), 10);
    }

    #[test]
    fn a_drag_of_the_border_gives_a_width() {
        let body = Rect::new(0, 1, 100, 20);
        // Left: the border is the last column of the sidebar.
        assert_eq!(drag_width(body, false, 39), 40);
        // Right: the border is the first column of the sidebar.
        assert_eq!(drag_width(body, true, 60), 40);
        assert_eq!(drag_width(body, false, 2), 10);
    }

    #[test]
    fn only_the_active_tab_has_a_close_mark() {
        assert_eq!(tab_label("a.rs", false, true), "  a.rs ✕  ");
        assert_eq!(tab_label("a.rs", false, false), "  a.rs  ");
        assert_eq!(tab_label("a.rs", true, false), "  a.rs ●  ");
        assert_eq!(tab_label("a.rs", true, true), "  a.rs ●  ");
    }

    #[test]
    fn the_breadcrumb_is_the_path_in_the_project() {
        let root = Path::new("/p");
        assert_eq!(breadcrumb(Some(Path::new("src/main.rs")), root), ["src", "main.rs"]);
        assert_eq!(breadcrumb(Some(Path::new("/p/a/b.txt")), root), ["a", "b.txt"]);
        assert_eq!(breadcrumb(Some(Path::new("/x/y.txt")), root), ["x", "y.txt"]);
        assert_eq!(breadcrumb(None, root), ["untitled"]);
    }

    #[test]
    fn the_project_name_is_the_name_of_the_folder() {
        assert_eq!(project_name(Path::new("/home/u/zen-editor")), "zen-editor");
        assert_eq!(project_name(Path::new("/")), "/");
    }

    #[test]
    fn a_long_name_ends_with_an_ellipsis() {
        assert_eq!(ellipsis("short.rs", 20), "short.rs");
        assert_eq!(ellipsis("board-hazy-island.excalidraw", 12), "board-hazy-…");
        assert_eq!(ellipsis("abc", 0), "");
    }

    #[test]
    fn build_folders_are_ignored_ones() {
        assert!(is_ignored("target") && is_ignored("__pycache__") && is_ignored("node_modules"));
        assert!(!is_ignored("src"));
    }

    #[test]
    fn the_thumb_of_the_scrollbar_follows_the_scroll() {
        assert_eq!(thumb(5, 10, 0), None); // all lines fit
        assert_eq!(thumb(100, 10, 0), Some((0, 1)));
        let (at, size) = thumb(100, 10, 90).unwrap();
        assert_eq!(at + size, 10);
        let (mid, _) = thumb(100, 10, 45).unwrap();
        assert!((4..=5).contains(&mid));
    }

    #[test]
    fn indent_guides_are_in_the_blank_columns_of_the_indent() {
        assert_eq!(guide_columns("            x", 4), vec![4, 8]);
        assert_eq!(guide_columns("  x", 4), Vec::<usize>::new());
        assert_eq!(guide_columns("\tx", 4), Vec::<usize>::new());
    }
}
