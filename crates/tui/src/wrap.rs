//! Soft wrap: long lines continue on the next screen rows. The text does not change.
//!
//! The first visible row is the row `sub` of the line `sy`. All the functions here work on the active tab.

use super::{App, width};
use std::ops::Range;

impl App {
    /// The cells that one screen row holds.
    pub(super) fn wrap_width(&self) -> usize {
        // The gutter, and one column for the scrollbar.
        self.edit_area.width.saturating_sub(self.gutter + 1).max(1) as usize
    }

    fn tab_size(&self, di: usize) -> usize {
        self.cfg.tab_size_for(self.docs[di].lang_name())
    }

    /// The screen rows of a line, as ranges of cells.
    pub(super) fn line_rows(&self, di: usize, line: usize) -> Vec<Range<usize>> {
        width::wrap_rows(&self.docs[di].buf.line_text(line), self.tab_size(di), self.wrap_width())
    }

    /// The row of a line that holds the char `col`. A cursor at the end of the line belongs to the last row.
    fn row_of(rows: &[Range<usize>], cell: usize) -> usize {
        rows.iter().rposition(|r| r.start <= cell).unwrap_or(0).min(rows.len() - 1)
    }

    /// Where the cursor is: its line, its row in that line, and the rows of the line.
    pub(super) fn cursor_row(&self) -> (usize, usize, Vec<Range<usize>>) {
        let d = &self.docs[self.active];
        let (line, col) = d.buf.line_col();
        let rows = self.line_rows(self.active, line);
        let cell = width::cell_at(&d.buf.line_text(line), col, self.tab_size(self.active));
        (line, Self::row_of(&rows, cell), rows)
    }

    /// Scroll so that the cursor shows.
    pub(super) fn follow_cursor_wrapped(&mut self) {
        let h = self.edit_area.height as usize;
        if h == 0 {
            return;
        }
        let a = self.active;
        let (line, row, rows) = self.cursor_row();
        let top = self.docs[a].sy.min(self.docs[a].buf.line_count() - 1);
        let sub = self.docs[a].sub.min(self.line_rows(a, top).len() - 1);
        let above = line < top || (line == top && row < sub);
        // The number of screen rows from the first visible row to the cursor row.
        let offset = (!above).then(|| {
            let (mut n, mut l) = (0, top);
            while l < line && n < h {
                n += self.line_rows(a, l).len() - if l == top { sub } else { 0 };
                l += 1;
            }
            (l == line).then(|| n + row - if line == top { sub } else { 0 })
        });
        let d = &mut self.docs[a];
        d.sx = 0;
        if offset.flatten().is_some_and(|o| o < h) {
            (d.sy, d.sub) = (top, sub);
        } else if above {
            // Show the line from its start, if all of it fits.
            (d.sy, d.sub) = (line, if rows.len() <= h { 0 } else { row });
        } else {
            // Put the cursor row on the last screen row, and walk back from it.
            let (mut l, mut r) = (line, row);
            for _ in 1..h {
                if r > 0 {
                    r -= 1;
                } else if l > 0 {
                    l -= 1;
                    r = self.line_rows(a, l).len() - 1;
                } else {
                    break;
                }
            }
            (self.docs[a].sy, self.docs[a].sub) = (l, r);
        }
    }

    /// Move the cursor one screen row up or down, in the same cell column of its row.
    pub(super) fn move_visual(&mut self, down: bool, select: bool) {
        let (line, row, rows) = self.cursor_row();
        let tab = self.tab_size(self.active);
        let b = &self.docs[self.active].buf;
        let cell = width::cell_at(&b.line_text(line), b.line_col().1, tab);
        let offset = cell - rows[row].start.min(cell);
        let target = if down {
            if row + 1 < rows.len() {
                Some((line, row + 1, rows.clone()))
            } else if line + 1 < b.line_count() {
                Some((line + 1, 0, self.line_rows(self.active, line + 1)))
            } else {
                None
            }
        } else if row > 0 {
            Some((line, row - 1, rows.clone()))
        } else if line > 0 {
            let above = self.line_rows(self.active, line - 1);
            Some((line - 1, above.len() - 1, above))
        } else {
            None
        };
        let b = &mut self.docs[self.active].buf;
        match target {
            Some((l, r, rows)) => {
                let text = b.line_text(l);
                let last = r + 1 == rows.len();
                // In a row that is not the last, the cursor stays inside the row.
                let cell = (rows[r].start + offset).min(if last { usize::MAX } else { rows[r].end.saturating_sub(1) });
                b.set_cursor_at(l, width::char_at(&text, cell, tab), select);
            }
            None => {
                let (l, c) = if down { (b.line_count() - 1, usize::MAX) } else { (0, 0) };
                b.set_cursor_at(l, c, select);
            }
        }
    }

    /// The line and the cell for a click at screen row `y` and column `x` of the text.
    pub(super) fn wrapped_click(&self, y: usize, x: usize) -> (usize, usize) {
        let d = &self.docs[self.active];
        let (mut line, mut row) = (d.sy.min(d.buf.line_count() - 1), d.sub);
        let mut rows = self.line_rows(self.active, line);
        row = row.min(rows.len() - 1);
        for _ in 0..y {
            if row + 1 < rows.len() {
                row += 1;
            } else if line + 1 < d.buf.line_count() {
                line += 1;
                row = 0;
                rows = self.line_rows(self.active, line);
            } else {
                break;
            }
        }
        let last = row + 1 == rows.len();
        let cell = rows[row].start + x;
        (line, if last { cell } else { cell.min(rows[row].end.saturating_sub(1)) })
    }

    pub(super) fn toggle_wrap(&mut self) {
        self.cfg.soft_wrap = !self.cfg.soft_wrap;
        let d = &mut self.docs[self.active];
        (d.sx, d.sub) = (0, 0);
        self.follow_cursor();
        self.msg = format!("Soft wrap {}.", if self.cfg.soft_wrap { "on" } else { "off" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const WORDS: &str = "aaaaaaaaaa bbbbbbbbbb cccccccccc dddddddddd eeeeeeeeee";

    /// Rows of 33 cells: the area is 40 wide, the gutter 6, and the scrollbar 1.
    fn app(text: &str) -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, text).unwrap();
        let mut app = App::new(vec![file], Config::parse("soft_wrap = true\nsidebar = false\n").0);
        app.view(40, 12);
        (app, dir)
    }

    fn many(n: usize) -> String {
        (0..n).map(|i| format!("{WORDS} {i}\n")).collect()
    }

    fn pane(app: &mut App) -> serde_json::Value {
        app.view(40, 12)["panes"][0].clone()
    }

    #[test]
    fn the_rows_use_the_width_of_the_edit_area() {
        let (app, _dir) = app(&format!("{WORDS}\nshort\n"));
        assert_eq!(app.wrap_width(), 33);
        assert_eq!(app.line_rows(0, 0), vec![0..33, 33..54]);
        assert_eq!(app.line_rows(0, 1), vec![0..5]);
    }

    #[test]
    fn a_long_line_shows_on_two_rows_and_only_the_first_has_a_number() {
        let (mut app, _dir) = app(&format!("{WORDS}\nshort\n"));
        let lines = pane(&mut app)["lines"].as_array().unwrap().clone();
        let text = |l: &serde_json::Value| l["spans"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect::<String>();
        assert_eq!(text(&lines[0]), "aaaaaaaaaa bbbbbbbbbb cccccccccc ");
        assert_eq!(text(&lines[1]), "dddddddddd eeeeeeeeee");
        assert_eq!(text(&lines[2]), "short");
        assert!(lines[0]["number"].as_str().unwrap().trim() == "1");
        assert_eq!(lines[1]["number"].as_str().unwrap().trim(), "", "a continuation row has no number");
        assert_eq!(lines[1]["number"].as_str().unwrap().len(), lines[0]["number"].as_str().unwrap().len());
        assert!(lines[2]["number"].as_str().unwrap().trim() == "2");
    }

    #[test]
    fn without_soft_wrap_a_long_line_stays_on_one_row() {
        let (mut app, _dir) = app(&format!("{WORDS}\nshort\n"));
        app.toggle_wrap();
        assert_eq!(app.msg, "Soft wrap off.");
        let lines = pane(&mut app)["lines"].as_array().unwrap().clone();
        assert_eq!(lines[1]["number"].as_str().unwrap().trim(), "2");
    }

    #[test]
    fn the_cursor_is_drawn_on_the_row_that_holds_it() {
        let (mut app, _dir) = app(&format!("{WORDS}\nshort\n"));
        app.docs[0].buf.set_cursor_at(0, 40, false);
        app.follow_cursor();
        let p = pane(&mut app);
        let area = p["area"].clone();
        // Char 40 is in the second row, at cell 40 - 33 = 7. The gutter is 6.
        assert_eq!(p["cursor"], serde_json::json!([area["x"].as_u64().unwrap() + 6 + 7, area["y"].as_u64().unwrap() + 1]));
    }

    #[test]
    fn scrolling_keeps_the_cursor_row_on_the_screen_in_both_directions() {
        let (mut app, _dir) = app(&many(40));
        let h = app.edit_area.height as usize;
        for line in [10, 39, 25, 3, 0, 39] {
            app.docs[0].buf.set_cursor_at(line, 2, false);
            app.follow_cursor();
            let p = pane(&mut app);
            let (y0, rows) = (p["area"]["y"].as_u64().unwrap(), p["lines"].as_array().unwrap().len());
            let y = p["cursor"][1].as_u64().unwrap();
            assert!(y >= y0 && (y - y0) as usize <= h.min(rows), "line {line}: row {} of {h}", y - y0);
        }
        // Going down to the last line puts its first row on the last screen row.
        let p = pane(&mut app);
        let n = p["lines"].as_array().unwrap().len() as u64;
        assert_eq!(p["cursor"][1].as_u64().unwrap() - p["area"]["y"].as_u64().unwrap(), n - 1);
    }

    #[test]
    fn down_and_up_move_by_screen_rows() {
        let (mut app, _dir) = app(&format!("{WORDS}\nshort\n"));
        app.docs[0].buf.set_cursor_at(0, 5, false);
        app.move_visual(true, false);
        assert_eq!(app.docs[0].buf.line_col(), (0, 38), "the second row of the line, same column");
        app.move_visual(true, false);
        assert_eq!(app.docs[0].buf.line_col(), (1, 5), "the next line, its end");
        app.move_visual(false, false);
        assert_eq!(app.docs[0].buf.line_col(), (0, 38), "back to the last row of line 1");
        app.move_visual(false, false);
        assert_eq!(app.docs[0].buf.line_col(), (0, 5));
        app.move_visual(false, false);
        assert_eq!(app.docs[0].buf.line_col(), (0, 0), "up at the top goes to the start");
        let b = &mut app.docs[0].buf;
        b.set_cursor_at(2, 0, false);
        app.move_visual(true, false);
        assert_eq!(app.docs[0].buf.line_col().0, 2, "down at the end stays");
    }

    #[test]
    fn shift_with_down_selects_across_rows() {
        let (mut app, _dir) = app(&format!("{WORDS}\nshort\n"));
        app.docs[0].buf.set_cursor_at(0, 5, false);
        app.move_visual(true, true);
        assert_eq!(app.docs[0].buf.selection(), Some((5, 38)));
    }

    #[test]
    fn a_click_finds_the_line_and_the_cell() {
        let (app, _dir) = app(&format!("{WORDS}\nshort\n"));
        assert_eq!(app.wrapped_click(0, 4), (0, 4));
        assert_eq!(app.wrapped_click(1, 4), (0, 37));
        assert_eq!(app.wrapped_click(1, 30), (0, 63), "past the end of the row: the end of the line");
        assert_eq!(app.wrapped_click(0, 40), (0, 32), "a row that continues keeps the click inside it");
        assert_eq!(app.wrapped_click(2, 1), (1, 1));
        assert_eq!(app.wrapped_click(9, 1), (2, 1), "below the text: the last line");
    }
}
