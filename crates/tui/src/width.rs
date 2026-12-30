use std::{borrow::Cow, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

struct Glyph<'a> {
    text: &'a str,
    chars: Range<usize>,
    cells: Range<usize>,
}

fn glyphs(text: &str, tab: usize) -> impl Iterator<Item = Glyph<'_>> {
    text.graphemes(true).scan((0, 0), move |(ch, cell), text| {
        let len = if text == "\t" { tab - *cell % tab } else { text.width() };
        let glyph = Glyph { text, chars: *ch..*ch + text.chars().count(), cells: *cell..*cell + len };
        (*ch, *cell) = (glyph.chars.end, glyph.cells.end);
        Some(glyph)
    })
}

fn simple(text: &str, through: usize) -> bool {
    text.as_bytes().iter().take(through.saturating_add(1)).all(|b| matches!(b, b' '..=b'~'))
}

pub(super) fn cell_at(text: &str, ch: usize, tab: usize) -> usize {
    if simple(text, ch) {
        return ch.min(text.len());
    }
    glyphs(text, tab).take_while(|g| g.chars.end <= ch).last().map_or(0, |g| g.cells.end)
}

pub(super) fn char_at(text: &str, cell: usize, tab: usize) -> usize {
    if simple(text, cell) {
        return cell.min(text.len());
    }
    let mut end = 0;
    for g in glyphs(text, tab) {
        if g.cells.end > cell {
            return g.chars.start;
        }
        end = g.chars.end;
    }
    end
}

pub(super) struct Visible<'a> {
    pub text: Cow<'a, str>,
    pub chars: Range<usize>,
}

pub(super) fn visible(text: &str, cells: Range<usize>, tab: usize) -> Vec<Visible<'_>> {
    if simple(text, cells.end) {
        return (cells.start.min(text.len())..cells.end.min(text.len()))
            .map(|i| Visible { text: Cow::Borrowed(&text[i..i+1]), chars: i..i+1 })
            .collect();
    }
    glyphs(text, tab).take_while(|g| g.cells.start < cells.end).filter_map(|g| {
        let start = g.cells.start.max(cells.start);
        let end = g.cells.end.min(cells.end);
        if start >= end {
            return None;
        }
        let text = if g.text == "\t" || start != g.cells.start || end != g.cells.end {
            Cow::Owned(" ".repeat(end - start))
        } else {
            Cow::Borrowed(g.text)
        };
        Some(Visible { text, chars: g.chars })
    }).collect()
}

/// Split a line into screen rows of at most `width` cells. A row is a range of cells of the whole line. The line
/// breaks after the last space that fits, or inside a word that is longer than a row. A glyph is never cut.
pub(super) fn wrap_rows(text: &str, tab: usize, width: usize) -> Vec<Range<usize>> {
    let width = width.max(1);
    let mut rows = vec![];
    let (mut start, mut soft, mut end) = (0, 0, 0);
    for g in glyphs(text, tab) {
        while g.cells.end - start > width && g.cells.start > start {
            // The glyph does not fit: break after the last space, or right before the glyph.
            let at = if soft > start { soft } else { g.cells.start };
            rows.push(start..at);
            start = at;
        }
        end = g.cells.end;
        if g.text.chars().all(char::is_whitespace) {
            soft = end;
        }
    }
    rows.push(start..end.max(start));
    rows
}

pub(super) fn crop(text: &str, cells: usize) -> &str {
    let mut left = cells;
    let end = text.grapheme_indices(true).find_map(|(i, glyph)| {
        if glyph.width() > left {
            return Some(i);
        }
        left -= glyph.width();
        None
    });
    &text[..end.unwrap_or(text.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tabs_and_graphemes_in_both_directions() {
        let line = "\t中e\u{301}👩\u{200d}💻z";
        assert_eq!(cell_at(line, 3, 4), 6);
        assert_eq!(cell_at(line, 7, 4), 9);
        assert_eq!(char_at(line, 3, 4), 0);
        assert_eq!(char_at(line, 5, 4), 1);
        assert_eq!(char_at(line, 8, 4), 4);
        assert_eq!(char_at(line, 9, 4), 7);
        let clipped: String = visible(line, 5..8, 4).into_iter().map(|g| g.text).collect();
        assert_eq!(clipped, " e\u{301} ");
    }

    fn rows(text: &str, width: usize) -> Vec<Range<usize>> {
        wrap_rows(text, 4, width)
    }

    #[test]
    fn a_short_line_is_one_row() {
        assert_eq!(rows("", 10), vec![0..0]);
        assert_eq!(rows("hello", 10), vec![0..5]);
        assert_eq!(rows("0123456789", 10), vec![0..10], "a line that fits exactly");
    }

    #[test]
    fn a_long_line_breaks_after_the_last_space_that_fits() {
        assert_eq!(rows("hello wonderful world", 12), [0..6, 6..16, 16..21]);
    }

    #[test]
    fn a_word_longer_than_the_row_breaks_inside_the_word() {
        assert_eq!(rows("abcdefghij", 4), [0..4, 4..8, 8..10]);
        assert_eq!(rows("ab abcdefghij", 4), [0..3, 3..7, 7..11, 11..13]);
    }

    #[test]
    fn the_rows_cover_the_whole_line_without_a_gap() {
        for (text, width) in [("a b c d e f g h i j k l", 5), ("\tfoo\tbar baz", 6), ("中文字符串很长的一行文字", 7), ("  indented   spaces   everywhere  ", 8), ("x", 1), ("aaaa bbbb", 4)] {
            let r = wrap_rows(text, 4, width);
            assert_eq!(r.first().unwrap().start, 0);
            let total = cell_at(text, text.chars().count(), 4);
            assert_eq!(r.last().unwrap().end, total, "{text:?}");
            assert!(r.windows(2).all(|w| w[0].end == w[1].start), "{text:?} {r:?}");
            // A row is never wider than the width, unless one glyph is.
            assert!(r.iter().all(|x| x.end - x.start <= width.max(2)), "{text:?} {r:?}");
        }
    }

    #[test]
    fn wide_glyphs_stay_whole() {
        // Each glyph is 2 cells wide. Width 5 holds 2 glyphs.
        assert_eq!(rows("中文字符", 5), [0..4, 4..8]);
        // A glyph wider than the row still gets a row.
        assert_eq!(rows("中", 1), vec![0..2]);
    }
}
