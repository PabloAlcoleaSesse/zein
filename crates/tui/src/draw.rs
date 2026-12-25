use super::{App, Focus, SIDEBAR_WIDTH, git, width};
use ratatui::{Frame, layout::{Constraint, Layout, Rect}, style::{Modifier, Style}, text::{Line, Span}, widgets::{Block, Borders, Paragraph}};
use zen_lsp::Severity;
use unicode_width::UnicodeWidthStr;

impl App {
    pub(super) fn draw(&mut self, f: &mut Frame) {
        let [tabs, body, status] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
        let (side, edit) = if self.sidebar {
            let [s, e] = Layout::horizontal([Constraint::Length(SIDEBAR_WIDTH), Constraint::Min(1)]).areas(body);
            (s, e)
        } else {
            (Rect::default(), body)
        };

        self.draw_tabs(f, tabs);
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
        self.draw_status(f, status);
        self.draw_overlay(f, edit);
    }

    fn draw_tabs(&mut self, f: &mut Frame, area: Rect) {
        self.tab_hits.clear();
        let mut spans = vec![];
        let mut x = area.x;
        for (i, d) in self.docs.iter().enumerate() {
            let label = format!(" {}{} ✕ ", d.name(), if d.buf.is_dirty() { "*" } else { "" });
            let w = label.width().min(u16::MAX as usize) as u16;
            let end = x.saturating_add(w);
            self.tab_hits.push((x, end));
            x = end;
            let style = if i == self.active {
                Style::new().fg(self.cfg.theme.tab_active_fg).bg(self.cfg.theme.tab_active_bg).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(self.cfg.theme.gutter)
            };
            spans.push(Span::styled(label, style));
        }
        f.render_widget(Paragraph::new(Line::from(spans)).style(Style::new().bg(self.cfg.theme.bar_bg)), area);
    }

    fn draw_sidebar(&mut self, f: &mut Frame, area: Rect) {
        let block = Block::new().borders(Borders::RIGHT).border_style(Style::new().fg(self.cfg.theme.gutter));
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
                let theme = &self.cfg.theme;
                let mut style = if n.dir { Style::new().fg(theme.dir) } else { Style::new() };
                match n.path.strip_prefix(&self.root).ok().and_then(|p| self.git_status.get(p)) {
                    Some('?' | 'A') => style = style.fg(theme.git_added),
                    Some('D') => style = style.fg(theme.git_deleted),
                    Some(_) => style = style.fg(theme.git_modified),
                    None => {}
                }
                if i == self.sel {
                    style = if self.focus == Focus::Sidebar {
                        style.add_modifier(Modifier::REVERSED)
                    } else {
                        style.bg(self.cfg.theme.selection)
                    };
                }
                Line::styled(format!("{}{mark}{name}", "  ".repeat(n.depth)), style)
            })
            .collect();
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn draw_editor(&mut self, f: &mut Frame, pane: usize, di: usize, sx: usize, sy: usize) {
        let area = self.pane_rects[pane];
        let focused = pane == self.pane;
        let digits = self.docs[di].buf.line_count().to_string().len();
        let g = (digits as u16 + 3).max(5); // mark, digits, space
        if focused {
            self.gutter = g;
            self.edit_area = area; // includes the gutter
        }
        let text_w = area.width.saturating_sub(g) as usize;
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
            let glyphs = width::visible(&full, sx..sx + text_w, tab);
            let mut styles = vec![Style::new(); glyphs.len()];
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
            let num_color = match worst {
                Some(Severity::Error) => theme.error,
                Some(_) => theme.warning,
                None if ln == cur_line => theme.accent,
                None => theme.gutter,
            };
            let num_style = Style::new().fg(num_color);
            let mark = match d.marks.get(&ln) {
                Some(git::Mark::Added) => Span::styled("▎", Style::new().fg(theme.git_added)),
                Some(git::Mark::Modified) => Span::styled("▎", Style::new().fg(theme.git_modified)),
                Some(git::Mark::Deleted) => Span::styled("▁", Style::new().fg(theme.git_deleted)),
                None => Span::raw(" "),
            };
            let mut spans = vec![mark, Span::styled(format!("{:>w$} ", ln + 1, w = g as usize - 2), num_style)];
            let mut i = 0;
            while i < glyphs.len() {
                let mut j = i + 1;
                while j < glyphs.len() && styles[j] == styles[i] {
                    j += 1;
                }
                spans.push(Span::styled(glyphs[i..j].iter().map(|g| g.text.as_ref()).collect::<String>(), styles[i]));
                i = j;
            }
            lines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(lines), area);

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
        let file = d.buf.path.as_ref().map_or("untitled".into(), |p| p.display().to_string());
        // A problem on the cursor line shows its message, if there is no other message.
        let problem = d.diags.iter().find(|g| g.line <= l && l <= g.end_line).and_then(|g| g.message.lines().next());
        let note = if self.msg.is_empty() { problem.unwrap_or("") } else { self.msg.as_str() };
        let left = if note.is_empty() { format!(" {file}") } else { format!(" {file} — {note}") };
        let lsp = d.lang().and_then(|l| self.servers.get(l.name())).map_or(String::new(), |s| format!("  {}", s.label()));
        let count = |sev: Severity| d.diags.iter().filter(|g| g.severity == sev).count();
        let problems = match (count(Severity::Error), count(Severity::Warning)) {
            (0, 0) => String::new(),
            (e, w) => format!("  E{e} W{w}"),
        };
        let right = format!("Ln {}, Col {}  UTF-8  {lang}{lsp}{problems} ", l + 1, c + 1);
        let hints = "Ctrl+K commands  Ctrl+P files  Ctrl+F find";
        let free = (area.width as usize).saturating_sub(left.width() + right.width());
        // Show the hints only if they fit with some space around them.
        let (mid, pad) = if note.is_empty() && free >= hints.len() + 4 {
            (hints, free - hints.len())
        } else {
            ("", free)
        };
        let (pre, post) = (pad / 2, pad - pad / 2);
        let style = Style::new().fg(self.cfg.theme.status_fg).bg(self.cfg.theme.status_bg);
        let text = format!("{left}{}{mid}{}{right}", " ".repeat(pre), " ".repeat(post));
        f.render_widget(Paragraph::new(text).style(style), area);
    }
}
