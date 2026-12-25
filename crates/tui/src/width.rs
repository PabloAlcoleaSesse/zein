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
}
