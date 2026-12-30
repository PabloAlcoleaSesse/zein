use super::{App, Focus, config::Color, git, icons, width};
use serde::Serialize;
use serde_json::{Value, json};
use zein_lsp::Severity;
use std::path::{Component, Path};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub(super) struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self { x, y, width, height }
    }
    pub fn right(self) -> u16 { self.x + self.width }
    pub fn bottom(self) -> u16 { self.y + self.height }
    pub fn contains(self, x: u16, y: u16) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Default, Clone, Copy, PartialEq, Serialize)]
struct Style {
    fg: Color,
    underline: Color,
    bold: bool,
    dim: bool,
    selected: bool,
    reverse: bool,
}

const MIN_SIDEBAR: u16 = 10;
pub(super) const COMPACT: u16 = 52;
/// From this height, the bars have space around them: the top bar has three rows, and a blank row follows the path.
const ROOMY: u16 = 16;

/// The text of a tab. Every tab has a close mark. A changed file shows a dot in its place.
pub(super) fn tab_label(icon: &str, name: &str, dirty: bool) -> String {
    let icon = if icon.is_empty() { String::new() } else { format!("{icon} ") };
    format!("  {icon}{name}{}  ", if dirty { " ●" } else { " ✕" })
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
    let w = width.min(body.width.saturating_sub(1));
    let side = Rect::new(if right { body.right() - w } else { body.x }, body.y, w, body.height);
    let edit = Rect::new(if right { body.x } else { side.right() }, body.y, body.width - w, body.height);
    (side, edit)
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
    // Send only the visible rows. Mouse input uses the same rectangles.
    pub(super) fn view(&mut self, w: u16, h: u16) -> Value {
        let overlay = self.dialog(w, h);
        if self.start.is_some() {
            return json!({"theme":self.cfg.theme, "overlay":overlay, "menu":self.menu(Rect::new(0, 0, w, h.saturating_sub(1)))});
        }
        let pad = u16::from(h >= ROOMY);
        let top = if h >= 9 { 3 } else { 2 } + 3 * pad;
        let frame = u16::from(self.cfg.frame && pad > 0);
        // Both frames use the blank row above the tabs and the row above the status bar.
        self.body = Rect::new(0, 2 + 3 * pad, w, h.saturating_sub(3 + 3 * pad + frame));
        let show = self.sidebar && (w >= COMPACT || self.focus == Focus::Sidebar);
        let target = if show { clamp_sidebar(self.side_width, w) } else { 0 };
        let mut width = target;
        if let Some((start, from)) = self.slide {
            let remaining = (1.0 - start.elapsed().as_secs_f32() / 0.12).max(0.0);
            width = (target as f32 + (from as f32 - target as f32) * remaining.powi(2)).round() as u16;
            if width == target { self.slide = None; }
        }
        let (side, column) = split_body(self.body, width > 1, self.cfg.sidebar_right, width);
        let column = Rect::new(column.x + frame, column.y, column.width.saturating_sub(2 * frame), column.height);
        let inset = u16::from(side.width > 0 && (self.cfg.sidebar_right || frame > 0));
        self.side_area = Rect::new(side.x + inset, side.y, side.width.saturating_sub(1 + frame), side.height);
        let rows = side.height as usize;
        self.side_off = self.side_off.min(self.sel).max((self.sel + 1).saturating_sub(rows));
        let n = self.panes.len() as u16;
        let space = column.width.saturating_sub(n - 1);
        let height = h.saturating_sub(top + 1 + frame);
        self.pane_rects = (0..n).map(|i| {
            let at = |k| (u32::from(space) * u32::from(k) / u32::from(n)) as u16;
            Rect::new(column.x + at(i) + i, top, at(i + 1) - at(i), height)
        }).collect();
        let side_rows = if self.source.side && rows > 3 { Some(self.source_side(rows)) } else { None };
        let area = self.pane_rects[self.pane];
        let resized = area != self.edit_area;
        self.edit_area = area;
        self.gutter = gutter_width(self.docs[self.active].buf.line_count(), self.cfg.line_numbers);
        if resized { self.follow_cursor(); }
        let d = &self.docs[self.active];
        let panes: Vec<_> = self.panes.iter().enumerate().map(|(i, p)| {
            if i == self.pane { self.pane_view(i, self.active, d.sx, d.sy) }
            else { self.pane_view(i, p.doc, p.sx, p.sy) }
        }).collect();
        let icons = self.cfg.icons;
        let tabs: Vec<_> = self.docs.iter().map(|doc| tab_label(if icons { icons::file(&doc.name()) } else { "" }, &doc.name(), doc.buf.is_dirty())).collect();
        let tab_icons: Vec<_> = self.docs.iter().map(|doc| if icons { icons::file_color(&doc.name()) } else { Color::Reset }).collect();
        let target = self.target.as_ref().or(self.target_default.as_ref());
        let target = target.map(|t| ellipsis(&t.name, 24));
        let files: Vec<_> = if let Some(rows) = side_rows { rows } else { self.tree.iter().enumerate().skip(self.side_off).take(rows).map(|(i, n)| {
            let name = n.path.file_name().unwrap_or_default().to_string_lossy();
            let icon = match (self.cfg.icons, n.dir, n.open) {
                (true, true, true) => icons::FOLDER_OPEN,
                (true, true, false) => icons::FOLDER,
                (true, false, _) => icons::file(&name),
                (false, true, true) => "▾",
                (false, true, false) => "▸",
                _ => " ",
            };
            let t = &self.cfg.theme;
            let fg = match n.path.strip_prefix(&self.root).ok().and_then(|p| self.git_status.get(p)) {
                _ if is_ignored(&name) => t.gutter,
                Some('?' | 'A') => t.git_added,
                Some('D') => t.git_deleted,
                Some(_) => t.git_modified,
                None if n.dir => t.dir,
                None => t.fg,
            };
            let label = format!(" {icon} {name}");
            let icon_fg = match (self.cfg.icons, n.dir) {
                (false, _) => Color::Reset,
                (true, true) => icons::FOLDER_COLOR,
                (true, false) => icons::file_color(&name),
            };
            json!({"text": ellipsis(&label, (self.side_area.width as usize).saturating_sub(2 * n.depth)), "depth": n.depth, "fg": fg, "iconFg": icon_fg, "selected": i == self.sel})
        }).collect() };
        let (l, c) = d.buf.line_col();
        let problem = d.diags.iter().find(|g| g.line <= l && l <= g.end_line).and_then(|g| g.message.lines().next());
        let blame = self.blame_note();
        let note = if !self.msg.is_empty() { &self.msg } else { problem.or(blame.as_deref()).unwrap_or("") };
        let spec = d.path().and_then(|p| super::lsp::spec_for(p, &self.cfg.lsp));
        let lsp = spec.as_ref().and_then(|spec| self.servers.get(&spec.key)).map(|s| s.label());
        let count = |sev| d.diags.iter().filter(|g| g.severity == sev).count();
        let lang = match (d.lang(), &spec) {
            (Some(l), _) => format!("{l:?}"),
            // A language with a server and no colours: show its name.
            (None, Some(spec)) => spec.id.chars().next().map(|c| c.to_uppercase().chain(spec.id.chars().skip(1)).collect()).unwrap_or_default(),
            (None, None) => "Plain Text".into(),
        };
        let blank = self.docs.len() == 1 && d.buf.path.is_none() && !d.buf.is_dirty() && d.buf.len_chars() == 0;
        json!({
            "theme":self.cfg.theme, "overlay":overlay,
            "project":project_name(&self.root), "sideTitle":if self.source.side && rows > 3 { format!("Changes {}", self.branch) } else { String::new() }, "target":target, "icons":self.cfg.icons,
            "pad":pad, "frame":frame > 0, "markdown":d.buf.path.as_deref().is_some_and(super::read::is_markdown), "tabs":tabs, "tabIcons":tab_icons, "active":self.active, "column":column, "side":self.side_area, "files":files,
            "sidebarFocus":self.focus == Focus::Sidebar, "panes":panes, "blank":blank,
            "path":breadcrumb(d.buf.path.as_deref(), &self.root).join(" › "),
            "branch":self.branch, "dirty":!self.git_status.is_empty(), "note":note, "saving":d.saving,
            "line":l+1, "col":c+1, "lang":lang, "lsp":lsp, "errors":count(Severity::Error), "warnings":count(Severity::Warning)
        })
    }

    fn pane_view(&self, pane: usize, di: usize, sx: usize, sy: usize) -> Value {
        let area = self.pane_rects[pane];
        let focused = pane == self.pane;
        let g = gutter_width(self.docs[di].buf.line_count(), self.cfg.line_numbers);
        let text_w = area.width.saturating_sub(g + 1) as usize; // the last column is the scrollbar
        let theme = &self.cfg.theme;
        let d = &self.docs[di];
        let (cur_line, sel) = d.buf.cursor_view(self.panes[pane].id);
        let tab = self.cfg.tab_size_for(d.lang_name());
        let pair = if focused && sel.is_none() && d.buf.extra_selections().is_empty() { d.buf.bracket_pair() } else { None };
        let mut cursor_at = None;
        let mut lines = Vec::with_capacity(area.height as usize);
        // What each screen row shows: the line, the first cell, the number of cells, and whether it
        // is the first and the last row of its line. With soft wrap, a line can take many rows.
        let wrap = self.cfg.soft_wrap;
        let count = d.buf.line_count();
        let mut plan: Vec<(usize, usize, usize, bool, bool)> = vec![];
        if wrap {
            let (mut ln, mut sub) = (sy.min(count - 1), if focused { d.sub } else { 0 });
            while plan.len() < area.height as usize && ln < count {
                let rows = width::wrap_rows(&d.buf.line_text(ln), tab, text_w);
                let sub_here = sub.min(rows.len() - 1);
                for (k, r) in rows.iter().enumerate().skip(sub_here).take(area.height as usize - plan.len()) {
                    plan.push((ln, r.start, r.end - r.start, k == 0, k + 1 == rows.len()));
                }
                (ln, sub) = (ln + 1, 0);
            }
        } else {
            plan.extend((sy..count).take(area.height as usize).map(|ln| (ln, sx, text_w, true, true)));
        }
        for (row, &(ln, sx, text_w, first_row, last_row)) in plan.iter().enumerate() {
            let start = d.buf.line_start(ln);
            let full = d.buf.line_text(ln);
            if focused && ln == cur_line {
                let c = width::cell_at(&full, d.buf.line_col().1, tab);
                if c >= sx && (c < sx + text_w || (wrap && last_row && c == sx + text_w)) {
                    cursor_at = Some((c - sx, row));
                }
            }
            let line_len_chars = full.chars().count();
            let mut glyphs = width::visible(&full, sx..sx + text_w, tab);
            let mut styles = vec![Style::default(); glyphs.len()];
            // Indent guides: a faint line in the blank columns of the indent.
            for col in guide_columns(&full, tab) {
                if let Some(k) = glyphs.iter().position(|g| g.chars.start == col && g.text == " ") {
                    glyphs[k].text = std::borrow::Cow::Borrowed("│");
                    styles[k] = Style { fg: theme.gutter, dim: true, ..Style::default() };
                }
            }
            let visible = |a, b| {
                glyphs.partition_point(|g| g.chars.end <= a)..glyphs.partition_point(|g| g.chars.start < b)
            };
            for &(a, b, class) in d.hl.as_ref().and_then(|h| h.get(ln)).map_or(&[][..], |v| &v[..]) {
                if let Some(color) = theme.syntax(class) {
                    styles[visible(a, b)].fill(Style { fg: color, bold: class == zein_syntax::Class::Heading, ..Style::default() });
                }
            }
            let mut worst: Option<Severity> = None;
            for dg in d.diags.iter().filter(|g| g.line <= ln && ln <= g.end_line) {
                let from = if dg.line == ln { zein_lsp::char_col(&full, dg.col) } else { 0 };
                let to = if dg.end_line == ln { zein_lsp::char_col(&full, dg.end_col) } else { usize::MAX };
                let to = if to <= from { from + 1 } else { to };
                let color = match dg.severity {
                    Severity::Error => theme.error,
                    _ => theme.warning,
                };
                for style in &mut styles[visible(from, to)] {
                    style.underline = color;
                }
                worst = match (worst, dg.severity) {
                    (Some(Severity::Error), _) | (_, Severity::Error) => Some(Severity::Error),
                    _ => Some(dg.severity),
                };
            }
            if let Some((s, e)) = sel {
                for st in &mut styles[visible(s.saturating_sub(start), e.saturating_sub(start))] {
                    st.selected = true;
                }
            }
            // The two brackets of a pair, when the cursor is at one of them.
            if let Some((x, y)) = pair {
                for at in [x, y] {
                    if at >= start && at < start + line_len_chars {
                        for st in &mut styles[visible(at - start, at - start + 1)] {
                            st.bold = true;
                            st.fg = theme.accent;
                        }
                    }
                }
            }
            // The other cursors: a selection, or a caret that shows as a reversed cell.
            let mut caret_at_end = false;
            let line_len = line_len_chars;
            for &(s, e) in d.buf.extra_selections() {
                if s == e {
                    if s >= start && s <= start + line_len {
                        let range = visible(s - start, s - start + 1);
                        caret_at_end |= s - start == line_len;
                        for st in &mut styles[range] {
                            st.reverse = true;
                        }
                    }
                } else if e > start && s <= start + line_len {
                    for st in &mut styles[visible(s.saturating_sub(start), e.saturating_sub(start))] {
                        st.selected = true;
                    }
                }
            }
            let num_color = match worst {
                Some(Severity::Error) => theme.error,
                Some(_) => theme.warning,
                None if ln == cur_line => theme.accent,
                None => theme.gutter,
            };
            let (mark, color) = match d.marks.get(&ln).filter(|_| first_row) {
                Some(git::Mark::Added) => ("▎", theme.git_added),
                Some(git::Mark::Modified) => ("▎", theme.git_modified),
                Some(git::Mark::Deleted) => ("▁", theme.git_deleted),
                None => (" ", theme.fg),
            };
            let mut spans = Vec::new();
            let mut i = 0;
            while i < glyphs.len() {
                let mut j = i + 1;
                while j < glyphs.len() && styles[j] == styles[i] {
                    j += 1;
                }
                spans.push(json!({"text":glyphs[i..j].iter().map(|g| g.text.as_ref()).collect::<String>(), "style":styles[i]}));
                i = j;
            }
            if caret_at_end {
                spans.push(json!({"text":" ","style":{"reverse":true}}));
            }
            let number = match (self.cfg.line_numbers, first_row) {
                (true, true) => format!("{:>w$}  ", ln+1, w=g as usize-3),
                (true, false) => " ".repeat(g as usize - 1),
                (false, _) => " ".to_string(),
            };
            lines.push(json!({"mark":mark,"color":color,"number":number,
                "fg":num_color,"current":focused && ln==cur_line && self.cfg.highlight_line,"spans":spans}));
        }
        let cursor = cursor_at.filter(|_| self.focus == Focus::Editor)
            .map(|(c, row)| (area.x as usize + g as usize + c, area.y as usize + row));
        json!({"area":area,"lines":lines,"cursor":cursor,"thumb":thumb(d.buf.line_count(),area.height as usize,sy)})
    }
}

/// Columns of the gutter: the Git mark, the line number and two spaces. Without numbers it is the mark and a space.
pub(super) fn gutter_width(lines: usize, numbers: bool) -> u16 {
    if numbers { (lines.to_string().len() as u16 + 4).max(6) } else { 2 }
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
    fn the_files_fit_inside_the_frame_on_either_side() {
        let mut app = App::new(vec![], crate::Config::parse("frame = true").0);
        app.tree = (0..10).map(|i| crate::Node { path: format!("file{i}").into(), depth: 0, dir: false, open: false }).collect();
        app.sel = 9;
        for (right, x) in [(false, 1), (true, 73)] {
            app.cfg.sidebar_right = right;
            let view = app.view(100, 16);
            assert_eq!(app.side_area, Rect::new(x, 5, 26, 9));
            assert_eq!(app.edit_area.bottom(), app.side_area.bottom());
            assert_eq!(view["files"][8]["selected"], true);
            assert!(!app.side_area.contains(x, 14));
            app.run(crate::keys::Cmd::ToggleSidebar, false);
            assert_eq!(app.slide.take().unwrap().1, 28);
            app.sidebar = true;
        }
        let view = app.view(100, 15);
        assert_eq!(view["frame"], false);
        assert_eq!(app.side_area, Rect::new(73, 2, 27, 12));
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
    fn every_tab_has_a_close_mark() {
        assert_eq!(tab_label("", "a.rs", false), "  a.rs ✕  ");
        assert_eq!(tab_label("", "a.rs", true), "  a.rs ●  ");
        assert_eq!(tab_label("I", "a.rs", false), "  I a.rs ✕  ");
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
        assert_eq!(project_name(Path::new("/home/u/zein")), "zein");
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

    #[test]
    fn the_gutter_is_narrow_without_line_numbers() {
        assert_eq!((gutter_width(5, true), gutter_width(12345, true), gutter_width(12345, false)), (6, 9, 2));
    }

    #[test]
    fn the_brackets_of_a_pair_are_bold_in_the_accent_colour() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.rs");
        std::fs::write(&file, "f(a, b)\n").unwrap();
        let mut app = App::new(vec![file], crate::Config::parse("theme = \"zein-dark\"").0);
        app.docs[app.active].buf.set_cursor_at(0, 1, false);
        let view = app.view(100, 20);
        let spans = view["panes"][0]["lines"][0]["spans"].as_array().unwrap().clone();
        let bold: Vec<&str> = spans.iter().filter(|s| s["style"]["bold"] == true).map(|s| s["text"].as_str().unwrap()).collect();
        assert_eq!(bold, ["(", ")"]);
        app.docs[app.active].buf.set_cursor_at(0, 3, false);
        let view = app.view(100, 20);
        let spans = view["panes"][0]["lines"][0]["spans"].as_array().unwrap();
        assert!(spans.iter().all(|s| s["style"]["bold"] != true), "no bracket at the cursor");
    }
}
