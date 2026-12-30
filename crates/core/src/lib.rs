//! Text engine: a rope-backed buffer with a cursor and an optional selection.
//! Positions are char indices. Lines and columns count chars.

pub mod fuzzy;
pub mod search;
pub mod storage;

pub use ropey::Rope as Text;
use ropey::{Rope, RopeSlice};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};
use storage::{Revision, SaveOutcome};

struct Splice {
    at: usize,
    removed: String,
    inserted: String,
}

pub use regex::Regex;

/// Compile a find pattern. Like `Buffer::find`, a pattern without capital letters ignores case.
/// An escape such as `\D` does not count as a capital letter.
pub fn regex(pattern: &str) -> Result<Regex, regex::Error> {
    let mut escaped = false;
    let mut capital = false;
    for c in pattern.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c.is_ascii_uppercase() {
            capital = true;
            break;
        }
    }
    regex::RegexBuilder::new(pattern)
        .case_insensitive(!capital)
        .build()
}

#[derive(Clone, Copy)]
enum MultiOp<'a> {
    Insert(&'a str),
    Backspace,
    Delete,
}

enum EditText {
    Single(Splice),
    /// Each match has its own replacement (regular expression groups).
    Mapped(Vec<(usize, String, String)>),
    Multiple {
        matches: Vec<(usize, String)>,
        inserted: String,
    },
}

#[derive(Clone, Copy, Default)]
struct CursorState {
    pos: usize,
    anchor: Option<usize>,
    goal_col: usize,
}

struct Edit {
    text: EditText,
    cursor_before: usize,
    anchor_before: Option<usize>,
    cursor_after: usize,
}

pub struct TextChange {
    /// The line and UTF-16 column of each end of the range in the old text.
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub text: String,
}

struct TrackedText {
    before: Text,
    // The start, old end and new end, in chars.
    range: Option<(usize, usize, usize)>,
}

/// The closing bracket of an opening one.
fn closing(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

#[derive(PartialEq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

pub struct Buffer {
    rope: Rope,
    pub path: Option<PathBuf>,
    revision: Option<Revision>,
    cursor: usize,
    anchor: Option<usize>,
    goal_col: usize,
    cursor_id: Option<usize>,
    other_cursors: Vec<(usize, CursorState)>,
    /// More selections, from `select_next`. Typing edits all of them. A caret has start == end.
    extras: Vec<(usize, usize)>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Length of `undo` at the last save or load. `None` if that state is lost.
    saved_at: Option<usize>,
    /// True while the next edit can merge into the last undo step.
    group_open: bool,
    /// Changes with every change of the text, undo and redo included.
    version: u64,
    tracked: Option<TrackedText>,
}

impl Buffer {
    #[allow(clippy::should_implement_trait)] // it cannot fail, so `FromStr` does not fit
    pub fn from_str(s: &str) -> Self {
        Self {
            rope: Rope::from_str(s),
            path: None,
            revision: None,
            cursor: 0,
            anchor: None,
            goal_col: 0,
            cursor_id: Some(0),
            other_cursors: Vec::new(),
            extras: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            saved_at: Some(0),
            group_open: false,
            version: 0,
            tracked: None,
        }
    }

    /// Open a file. A missing file gives an empty buffer that saves to `path`.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut b = match File::open(path) {
            Ok(f) => {
                let revision = Some(Revision::from_metadata(f.metadata()?));
                Self {
                    rope: Rope::from_reader(io::BufReader::new(f))?,
                    revision,
                    ..Self::from_str("")
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::from_str(""),
            Err(e) => return Err(e),
        };
        b.path = Some(path.to_path_buf());
        Ok(b)
    }

    pub fn save(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "buffer has no file name")
        })?;
        match storage::save_text(path, &self.rope, self.revision)? {
            SaveOutcome::Saved(revision) => {
                self.mark_saved(revision, self.version);
                Ok(())
            }
            SaveOutcome::Changed(_) => Err(io::Error::other("file changed on disk")),
        }
    }

    pub fn revision(&self) -> Option<Revision> {
        self.revision
    }

    pub fn save_snapshot(&mut self) -> Text {
        self.group_open = false;
        self.snapshot()
    }

    pub fn mark_saved(&mut self, revision: Revision, version: u64) {
        self.revision = Some(revision);
        self.saved_at = (version == self.version).then_some(self.undo.len());
        self.group_open = false;
    }

    pub fn reload(&mut self, new: Self) {
        let (line, col) = self.line_col();
        let len = new.rope.len_chars();
        self.rope = new.rope;
        self.revision = new.revision;
        for (_, cursor) in &mut self.other_cursors {
            cursor.pos = cursor.pos.min(len);
            cursor.anchor = None;
        }
        self.set_cursor_at(line, col, false);
        self.undo.clear();
        self.redo.clear();
        self.saved_at = Some(0);
        self.version += 1;
        if let Some(track) = &mut self.tracked {
            track.range = Some((0, track.before.len_chars(), len));
        }
    }

    pub fn from_recovery(reader: impl io::Read, path: Option<PathBuf>) -> io::Result<Self> {
        Ok(Self {
            rope: Rope::from_reader(reader)?,
            path,
            saved_at: None,
            ..Self::from_str("")
        })
    }

    pub fn apply_recovery(&mut self, recovered: Self) {
        self.reload(recovered);
        self.saved_at = None;
    }

    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn text(&self) -> String {
        self.rope.to_string()
    }
    pub fn snapshot(&self) -> Text {
        self.rope.clone()
    }

    pub fn track_text_changes(&mut self) {
        self.tracked = Some(TrackedText {
            before: self.snapshot(),
            range: None,
        });
    }

    pub fn take_text_change(&mut self) -> Option<TextChange> {
        let track = self.tracked.as_mut()?;
        let (mut start, mut old_end, mut new_end) = track.range.take()?;
        let old = &track.before;
        // An LSP range cannot end between CR and LF. Include the other half of the pair.
        let splits_crlf = |at: usize| {
            at > 0 && old.get_char(at - 1) == Some('\r') && old.get_char(at) == Some('\n')
        };
        if splits_crlf(start) {
            start -= 1;
        }
        if splits_crlf(old_end) {
            old_end += 1;
            new_end += 1;
        }
        let position = |at: usize| {
            let line = old.char_to_line(at);
            let col = old.char_to_utf16_cu(at) - old.char_to_utf16_cu(old.line_to_char(line));
            (line, col)
        };
        let change = TextChange {
            start: position(start),
            end: position(old_end),
            text: self.rope.slice(start..new_end).to_string(),
        };
        track.before = self.rope.clone();
        Some(change)
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_at != Some(self.undo.len())
    }
    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }
    /// The line of the char `pos`.
    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.rope.len_chars()))
    }
    /// The text of the chars `start..end`.
    pub fn slice_text(&self, start: usize, end: usize) -> String {
        let len = self.rope.len_chars();
        self.rope.slice(start.min(len)..end.min(len)).to_string()
    }
    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }
    pub fn line_text(&self, line: usize) -> String {
        let mut text = self.rope.line(line).to_string();
        text.truncate(text.trim_end_matches(['\n', '\r']).len());
        text
    }
    fn line_len(&self, line: usize) -> usize {
        if line + 1 == self.line_count() {
            return self.rope.len_chars() - self.line_start(line);
        }
        let slice = self.rope.line(line);
        slice.len_chars() - Self::ending(slice).len()
    }

    fn line_ending(&self, line: usize) -> &'static str {
        Self::ending(self.rope.line(line))
    }

    fn ending(slice: RopeSlice<'_>) -> &'static str {
        let last = slice.len_chars().checked_sub(1);
        match last.map(|i| slice.char(i)) {
            Some('\n')
                if last
                    .and_then(|i| i.checked_sub(1))
                    .is_some_and(|i| slice.char(i) == '\r') =>
            {
                "\r\n"
            }
            Some('\n') => "\n",
            Some('\r') => "\r",
            _ => "",
        }
    }

    fn preferred_ending(&self, line: usize) -> &'static str {
        let ending = self.line_ending(line);
        if !ending.is_empty() {
            return ending;
        }
        match line.checked_sub(1).map(|p| self.line_ending(p)) {
            Some("\r\n") => "\r\n",
            Some("\r") => "\r",
            _ => "\n",
        }
    }

    fn splits_crlf(&self, at: usize) -> bool {
        at > 0 && self.char_at(at) == Some('\n') && self.char_at(at - 1) == Some('\r')
    }

    /// Cursor position as a char index.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Cursor position as (line, column), both zero-based.
    pub fn line_col(&self) -> (usize, usize) {
        let line = self.rope.char_to_line(self.cursor);
        (line, self.cursor - self.rope.line_to_char(line))
    }

    /// Selection as an ordered char range. `None` if it is empty.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.cursor).then(|| (a.min(self.cursor), a.max(self.cursor)))
    }

    fn cursor_state(&self, id: usize) -> CursorState {
        if Some(id) == self.cursor_id {
            CursorState {
                pos: self.cursor,
                anchor: self.anchor,
                goal_col: self.goal_col,
            }
        } else {
            self.other_cursors
                .iter()
                .find(|(key, _)| *key == id)
                .map_or_else(CursorState::default, |(_, state)| *state)
        }
    }

    pub fn cursor_view(&self, id: usize) -> (usize, Option<(usize, usize)>) {
        let c = self.cursor_state(id);
        let selection = c
            .anchor
            .filter(|&a| a != c.pos)
            .map(|a| (a.min(c.pos), a.max(c.pos)));
        (self.rope.char_to_line(c.pos), selection)
    }

    pub fn use_cursor(&mut self, id: usize) {
        if self.cursor_id == Some(id) {
            return;
        }
        let next = self.cursor_state(id);
        self.other_cursors.retain(|(key, _)| *key != id);
        if let Some(old) = self.cursor_id {
            self.other_cursors.push((old, self.cursor_state(old)));
        }
        (self.cursor, self.anchor, self.goal_col) = (next.pos, next.anchor, next.goal_col);
        self.cursor_id = Some(id);
        self.group_open = false;
    }

    pub fn copy_cursor_to(&mut self, id: usize) {
        self.other_cursors.retain(|(key, _)| *key != id);
        self.other_cursors.push((
            id,
            CursorState {
                pos: self.cursor,
                anchor: self.anchor,
                goal_col: self.goal_col,
            },
        ));
    }

    pub fn forget_cursor(&mut self, id: usize) {
        if self.cursor_id == Some(id) {
            self.cursor_id = None;
        }
        self.other_cursors.retain(|(key, _)| *key != id);
    }

    // ----- several cursors -----

    /// The selections that `select_next` added. The main selection is not in this list.
    pub fn extra_selections(&self) -> &[(usize, usize)] {
        &self.extras
    }

    /// Go back to one cursor. The main selection stays.
    pub fn collapse_cursors(&mut self) {
        self.extras.clear();
    }

    /// The word around `pos`, as a char range.
    pub fn word_at(&self, pos: usize) -> Option<(usize, usize)> {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (mut start, mut end) = (pos, pos);
        while start > 0 && word(self.rope.char(start - 1)) {
            start -= 1;
        }
        while end < self.rope.len_chars() && word(self.rope.char(end)) {
            end += 1;
        }
        (start < end).then_some((start, end))
    }

    /// The first match of `needle` at `from` or after it, with a wrap. It matches case.
    fn find_exact(&self, needle: &str, from: usize) -> Option<usize> {
        let len = self.rope.len_chars();
        let from = from.min(len);
        let mut hit = None;
        self.scan(needle, false, from, len, |p| {
            hit = Some(p);
            false
        });
        if hit.is_none() {
            let upto = (from + needle.chars().count()).min(len);
            self.scan(needle, false, 0, upto, |p| {
                hit = Some(p);
                false
            });
        }
        hit
    }

    /// Without a selection, select the word at the cursor. With one, add the next match of the
    /// selected text as a new selection. It returns false if there is nothing to add.
    pub fn select_next(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            let Some((s, e)) = self.word_at(self.cursor) else {
                return false;
            };
            self.select(s, e);
            return true;
        };
        let needle = self.rope.slice(start..end).to_string();
        let from = self
            .extras
            .iter()
            .map(|r| r.1)
            .chain([end])
            .max()
            .unwrap_or(end);
        let Some(at) = self.find_exact(&needle, from) else {
            return false;
        };
        let found = (at, at + (end - start));
        if found == (start, end) || self.extras.contains(&found) {
            return false;
        }
        self.extras.push((start, end));
        self.extras.sort_unstable();
        self.select(found.0, found.1);
        true
    }

    /// Apply one edit at the main selection and at all the extra ones, as one undo step.
    fn multi_edit(&mut self, op: MultiOp) {
        let main = self.selection().unwrap_or((self.cursor, self.cursor));
        let mut all: Vec<((usize, usize), bool)> =
            self.extras.drain(..).map(|r| (r, false)).collect();
        all.push((main, true));
        all.sort_unstable();
        let len = self.rope.len_chars();
        let inserted = match op {
            MultiOp::Insert(text) => text,
            _ => "",
        };
        let added = inserted.chars().count();
        let (mut floor, mut shift) = (0, 0isize);
        let (mut matches, mut carets) = (vec![], vec![]);
        for &((s, e), is_main) in &all {
            let (a, b) = match op {
                _ if s != e => (s, e),
                MultiOp::Backspace if s > 0 => (s - 1 - usize::from(self.splits_crlf(s - 1)), s),
                MultiOp::Delete if s < len => (s, s + 1 + usize::from(self.splits_crlf(s + 1))),
                _ => (s, s),
            };
            let a = a.max(floor); // two edits never overlap
            let b = b.max(a);
            floor = b;
            carets.push(((a as isize + shift) as usize + added, is_main));
            if a < b || added > 0 {
                matches.push((a, self.rope.slice(a..b).to_string(), inserted.to_string()));
            }
            shift += added as isize - (b - a) as isize;
        }
        if matches.is_empty() {
            self.extras = all.iter().filter(|r| !r.1).map(|r| r.0).collect();
            return;
        }
        let (cursor_before, anchor_before) = (self.cursor, self.anchor);
        let text = EditText::Mapped(matches);
        self.apply_edit(&text, true);
        self.record(Edit {
            text,
            cursor_before,
            anchor_before,
            cursor_after: cursor_before,
        });
        let main = carets.iter().find(|c| c.1).map_or(0, |c| c.0);
        self.finish_edit(main, None);
        let mut extras: Vec<(usize, usize)> = carets
            .iter()
            .filter(|c| !c.1 && c.0 != main)
            .map(|c| (c.0, c.0))
            .collect();
        extras.dedup();
        self.extras = extras;
    }

    // ----- editing -----

    pub fn insert_str(&mut self, s: &str) {
        if !self.extras.is_empty() {
            return self.multi_edit(MultiOp::Insert(s));
        }
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.replace_range(start, end, s);
    }

    /// Insert pasted text as its own undo step.
    pub fn paste(&mut self, s: &str) {
        self.group_open = false;
        if s.contains(['\r', '\n']) {
            let at = self.selection().map_or(self.cursor, |(start, _)| start);
            let ending = self.preferred_ending(self.rope.char_to_line(at));
            let text = s.replace("\r\n", "\n").replace('\r', "\n");
            if ending == "\n" {
                self.insert_str(&text);
            } else {
                self.insert_str(&text.replace('\n', ending));
            }
        } else {
            self.insert_str(s);
        }
        self.group_open = false;
    }

    pub fn selected_text(&self) -> Option<String> {
        let (s, e) = self.selection()?;
        Some(self.rope.slice(s..e).to_string())
    }

    pub fn backspace(&mut self) {
        if !self.extras.is_empty() {
            return self.multi_edit(MultiOp::Backspace);
        }
        match self.selection() {
            Some((s, e)) => self.replace_range(s, e, ""),
            None if self.cursor > 0 => {
                let c = self.cursor;
                let pair = closing(self.rope.char(c - 1))
                    .is_some_and(|close| self.char_at(c) == Some(close));
                let prev = c - 1;
                self.replace_range(
                    prev - usize::from(self.splits_crlf(prev)),
                    c + usize::from(pair),
                    "",
                );
            }
            None => {}
        }
    }

    fn char_at(&self, i: usize) -> Option<char> {
        (i < self.rope.len_chars()).then(|| self.rope.char(i))
    }

    /// Type one char. A bracket or a quote adds its pair, or wraps the selection.
    /// A closing char that is already at the cursor is skipped, not inserted again.
    pub fn type_char(&mut self, c: char) {
        if !self.extras.is_empty() {
            return self.multi_edit(MultiOp::Insert(c.encode_utf8(&mut [0; 4])));
        }
        let quote = matches!(c, '"' | '\'' | '`');
        let close = if quote { Some(c) } else { closing(c) };
        if let (Some((s, e)), Some(close)) = (self.selection(), close) {
            let inner = self.rope.slice(s..e).to_string();
            self.group_open = false;
            self.replace_range(s, e, &format!("{c}{inner}{close}"));
            let end = s + 1 + inner.chars().count();
            return self.finish_edit(end, Some(s + 1));
        }
        let (prev, next) = (
            self.cursor.checked_sub(1).and_then(|i| self.char_at(i)),
            self.char_at(self.cursor),
        );
        if (quote || matches!(c, ')' | ']' | '}')) && next == Some(c) && self.selection().is_none()
        {
            return self.right(false);
        }
        if let Some(close) = close {
            let word = |x: Option<char>| x.is_some_and(|x| x.is_alphanumeric() || x == '_');
            let room = if quote {
                !word(prev) && !word(next)
            } else {
                next.is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | ';'))
            };
            if room {
                let at = self.cursor;
                self.group_open = false;
                self.replace_range(at, at, &format!("{c}{close}"));
                return self.finish_edit(at + 1, None);
            }
        }
        self.insert_str(c.encode_utf8(&mut [0; 4]));
    }

    /// Insert a line break. The new line gets the indent of the line above. After an open
    /// bracket it gets one more `unit`. Between two brackets the closing one moves to its own line.
    pub fn insert_newline(&mut self, unit: &str) {
        if !self.extras.is_empty() {
            let ending = self.preferred_ending(self.rope.char_to_line(self.cursor));
            return self.multi_edit(MultiOp::Insert(ending));
        }
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let line = self.rope.char_to_line(start);
        let before: String = self.rope.slice(self.line_start(line)..start).to_string();
        let indent: String = before
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .collect();
        let opener = before
            .trim_end()
            .chars()
            .last()
            .filter(|&c| closing(c).is_some() && c != '"');
        let extra = if opener.is_some() { unit } else { "" };
        let between = opener.is_some_and(|o| self.char_at(end) == closing(o));
        let ending = self.preferred_ending(line);
        let head = format!("{ending}{indent}{extra}");
        let ins = if between {
            format!("{head}{ending}{indent}")
        } else {
            head.clone()
        };
        self.group_open = false;
        self.replace_range(start, end, &ins);
        if between {
            self.finish_edit(start + head.chars().count(), None);
        }
    }

    pub fn delete_forward(&mut self) {
        if !self.extras.is_empty() {
            return self.multi_edit(MultiOp::Delete);
        }
        match self.selection() {
            Some((s, e)) => self.replace_range(s, e, ""),
            None if self.cursor < self.rope.len_chars() => {
                let next = self.cursor + 1;
                self.replace_range(self.cursor, next + usize::from(self.splits_crlf(next)), "")
            }
            None => {}
        }
    }

    /// Delete from the start of the word before the cursor to the cursor.
    pub fn delete_word_left(&mut self) {
        match self.selection() {
            Some((s, e)) => self.replace_range(s, e, ""),
            None => self.replace_range(self.word_left_pos(), self.cursor, ""),
        }
    }

    // ----- line edits -----

    /// First and last line that a line command works on.
    /// A selection that ends at the start of a line does not include that line.
    fn touched_lines(&self) -> (usize, usize) {
        let (s, e) = self.selection().unwrap_or((self.cursor, self.cursor));
        let l0 = self.rope.char_to_line(s);
        let mut l1 = self.rope.char_to_line(e);
        if l1 > l0 && e == self.rope.line_to_char(l1) {
            l1 -= 1;
        }
        (l0, l1)
    }

    fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_len(line)
    }

    /// Set the cursor and anchor after a line edit. The edit is the last undo step.
    fn finish_edit(&mut self, cursor: usize, anchor: Option<usize>) {
        let end = self.rope.len_chars();
        self.cursor = cursor.min(end);
        self.anchor = anchor.map(|a| a.min(end));
        if let Some(last) = self.undo.last_mut() {
            last.cursor_after = self.cursor;
        }
        self.group_open = false;
        self.goal_col = self.line_col().1;
    }

    /// Copy the touched lines below themselves. The cursor moves into the copy.
    pub fn duplicate_lines(&mut self) {
        let (l0, l1) = self.touched_lines();
        let (a, b) = (self.line_start(l0), self.line_end(l1));
        let block = self.rope.slice(a..b).to_string();
        let ending = self.preferred_ending(l1);
        let shift = block.chars().count() + ending.len();
        let (c, an) = (self.cursor, self.anchor);
        self.group_open = false;
        self.replace_range(b, b, &format!("{ending}{block}"));
        self.finish_edit(c + shift, an.map(|x| x + shift));
    }

    pub fn move_lines_up(&mut self) {
        let (l0, l1) = self.touched_lines();
        if l0 == 0 {
            return;
        }
        let (p0, a, b) = (
            self.line_start(l0 - 1),
            self.line_start(l0),
            self.line_end(l1),
        );
        let prev_end = self.line_end(l0 - 1);
        let ending = self.rope.slice(prev_end..a);
        let prev = self.rope.slice(p0..prev_end).to_string();
        let block = self.rope.slice(a..b).to_string();
        let shift = a - p0;
        let (c, an) = (self.cursor, self.anchor);
        let map = |p: usize| if p <= b { p - shift } else { p };
        self.group_open = false;
        self.replace_range(p0, b, &format!("{block}{ending}{prev}"));
        self.finish_edit(map(c), an.map(map));
    }

    pub fn move_lines_down(&mut self) {
        let (l0, l1) = self.touched_lines();
        let next = l1 + 1;
        // No line below, or only the empty line after a final newline.
        if next >= self.line_count()
            || (next + 1 == self.line_count() && self.line_start(next) == self.rope.len_chars())
        {
            return;
        }
        let (a, b, n0, n1) = (
            self.line_start(l0),
            self.line_end(l1),
            self.line_start(next),
            self.line_end(next),
        );
        let block = self.rope.slice(a..b).to_string();
        let nxt = self.rope.slice(n0..n1).to_string();
        let ending = self.rope.slice(b..n0);
        let shift = nxt.chars().count() + n0 - b;
        let (c, an) = (self.cursor, self.anchor);
        let map = |p: usize| if p <= n0 { p + shift } else { p };
        self.group_open = false;
        self.replace_range(a, n1, &format!("{nxt}{ending}{block}"));
        self.finish_edit(map(c), an.map(map));
    }

    /// Add `unit` at the start of each touched line.
    pub fn indent_lines(&mut self, unit: &str) {
        let n = unit.chars().count();
        self.edit_lines(|l| (format!("{unit}{l}"), 0, n));
    }

    /// Remove up to `width` spaces, or one tab, at the start of each touched line.
    pub fn unindent_lines(&mut self, width: usize) {
        self.edit_lines(|l| {
            let spaces = l.chars().take(width).take_while(|&c| c == ' ').count();
            let cut = if spaces > 0 {
                spaces
            } else {
                usize::from(l.starts_with('\t'))
            };
            (l.chars().skip(cut).collect(), cut, 0)
        });
    }

    /// Rewrite each touched line. `f` returns the new line, the chars that it removed from the
    /// start and the chars that it added at the start. The cursor and the anchor follow their text.
    fn edit_lines(&mut self, f: impl Fn(&str) -> (String, usize, usize)) {
        let (l0, l1) = self.touched_lines();
        let (a, b) = (self.line_start(l0), self.line_end(l1));
        let edits: Vec<(String, usize, usize)> = (l0..=l1).map(|l| f(&self.line_text(l))).collect();
        let mut new = String::new();
        let mut offset = Vec::with_capacity(edits.len());
        let mut chars = 0;
        for (i, (text, _, _)) in edits.iter().enumerate() {
            offset.push(chars);
            new.push_str(text);
            if l0 + i < l1 {
                let ending = self.line_ending(l0 + i);
                new.push_str(ending);
                chars += text.chars().count() + ending.len();
            }
        }
        if new == self.rope.slice(a..b) {
            return;
        }
        let delta = new.chars().count() as isize - (b - a) as isize;
        let map = |p: usize| -> usize {
            let k = self.rope.char_to_line(p);
            if k < l0 {
                return p;
            }
            if k > l1 {
                return (p as isize + delta) as usize;
            }
            let new_start = offset[k - l0];
            let (_, removed, added) = &edits[k - l0];
            let col = p - self.rope.line_to_char(k);
            a + new_start + col.saturating_sub(*removed) + added
        };
        let (c, an) = (map(self.cursor), self.anchor.map(map));
        self.group_open = false;
        self.replace_range(a, b, &new);
        self.finish_edit(c, an);
    }

    // ----- find and replace -----

    /// Put the cursor at the char `pos` and drop the selection.
    pub fn goto_char(&mut self, pos: usize) {
        self.group_open = false;
        self.anchor = None;
        self.cursor = pos.min(self.rope.len_chars());
        self.goal_col = self.line_col().1;
    }

    /// Select `start..end`. The cursor goes to `end`.
    pub fn select(&mut self, start: usize, end: usize) {
        self.group_open = false;
        self.anchor = Some(start.min(self.rope.len_chars()));
        self.cursor = end.min(self.rope.len_chars());
        self.goal_col = self.line_col().1;
    }

    /// Find the next match of `query`, as a char range. It wraps around the text.
    /// Forward finds the first match that starts at `from` or after it.
    /// Backward finds the last match that starts before `from`.
    /// A query without capital letters ignores case.
    pub fn find(&self, query: &str, from: usize, forward: bool) -> Option<(usize, usize)> {
        if query.is_empty() {
            return None;
        }
        let fold = !query.chars().any(|c| c.is_ascii_uppercase());
        let needle = fold_ascii(query, fold);
        let qlen = query.chars().count();
        let len = self.rope.len_chars();
        let from = from.min(len);
        // A match that starts before `from` can end `qlen - 1` chars after it.
        let upto = (from + qlen).min(len);
        let mut hit = None;
        if forward {
            self.scan(&needle, fold, from, len, |p| {
                hit = Some(p);
                false
            });
            if hit.is_none() {
                self.scan(&needle, fold, 0, upto, |p| {
                    hit = Some(p);
                    false
                });
            }
        } else {
            self.scan(&needle, fold, 0, upto, |p| {
                if p < from {
                    hit = Some(p);
                }
                p < from
            });
            if hit.is_none() {
                self.scan(&needle, fold, from, len, |p| {
                    hit = Some(p);
                    true
                });
            }
        }
        hit.map(|p| (p, p + qlen))
    }

    /// Call `f` with the char index of each match of `needle` in `start..end`, in order.
    /// Stop when `f` returns false. If `fold` is set, lower the text as it comes in.
    fn scan(
        &self,
        needle: &str,
        fold: bool,
        start: usize,
        end: usize,
        mut f: impl FnMut(usize) -> bool,
    ) {
        let mut buf = String::new(); // the carried tail, then the next chunk
        let mut buf_start = start; // char index of the first char in `buf`
        for chunk in self.rope.slice(start..end).chunks() {
            let at = buf.len();
            buf.push_str(chunk);
            if fold {
                buf[at..].make_ascii_lowercase();
            }
            let (mut last_byte, mut col, mut matched_end) = (0, buf_start, 0);
            for (i, _) in buf.match_indices(needle) {
                col += buf[last_byte..i].chars().count();
                last_byte = i;
                matched_end = i + needle.len();
                if !f(col) {
                    return;
                }
            }
            // A match can cross into the next chunk. Keep a tail that is too short to hold one.
            let mut keep = matched_end.max(buf.len().saturating_sub(needle.len() - 1));
            while !buf.is_char_boundary(keep) {
                keep += 1;
            }
            buf_start += buf[..keep].chars().count();
            buf.drain(..keep);
        }
    }

    /// Replace the selection with `with` if the selection is a match of `query`.
    pub fn replace_match(&mut self, query: &str, with: &str) -> bool {
        let fold = !query.chars().any(|c| c.is_ascii_uppercase());
        match self.selected_text() {
            Some(t) if !query.is_empty() && fold_ascii(&t, fold) == fold_ascii(query, fold) => {
                self.group_open = false;
                self.insert_str(with);
                self.group_open = false;
                true
            }
            _ => false,
        }
    }

    /// Remove the spaces and tabs at the end of each line, and end the text with a line break.
    /// It is one undo step. It returns false if the text did not change.
    pub fn tidy(&mut self, trim: bool, final_newline: bool) -> bool {
        let mut edits: Vec<(usize, String, String)> = vec![];
        if trim {
            for i in 0..self.rope.len_lines() {
                let start = self.rope.line_to_char(i);
                let line = self.rope.line(i).to_string();
                let text = line.trim_end_matches(['\n', '\r']);
                let kept = text.trim_end_matches([' ', '\t']);
                if kept.len() < text.len() {
                    edits.push((
                        start + kept.chars().count(),
                        text[kept.len()..].to_string(),
                        String::new(),
                    ));
                }
            }
        }
        let end = self.rope.len_chars();
        if final_newline && end > 0 && self.rope.char(end - 1) != '\n' {
            // Spaces at the end of the last line are already in `edits` when `trim` is set.
            edits.push((end, String::new(), "\n".to_string()));
        }
        if edits.is_empty() {
            return false;
        }
        self.record_mapped(edits);
        true
    }

    /// Apply edits `(position, removed text, inserted text)`, all in the coordinates of the current text and
    /// sorted by position, as one undo step. The cursor and the anchor stay in their text.
    fn record_mapped(&mut self, edits: Vec<(usize, String, String)>) {
        let map = |p: usize| -> usize {
            let mut p2 = p as isize;
            for (at, removed, inserted) in &edits {
                if *at < p || (*at == p && removed.is_empty()) {
                    p2 += inserted.chars().count() as isize;
                    p2 -= removed.chars().count().min(p - at) as isize;
                }
            }
            p2 as usize
        };
        let (cursor_before, anchor_before) = (self.cursor, self.anchor);
        let (cursor, anchor) = (map(self.cursor), self.anchor.map(map));
        let text = EditText::Mapped(edits);
        self.apply_edit(&text, true);
        self.record(Edit {
            text,
            cursor_before,
            anchor_before,
            cursor_after: cursor,
        });
        self.finish_edit(cursor, anchor);
    }

    /// Apply edits `(start, end, new text)` in char positions of the current text, as one undo step. The edits
    /// can come in any order. One that overlaps an earlier one, one outside the text and one that changes nothing
    /// are skipped. It returns the number of edits that it made.
    pub fn edit_ranges(&mut self, mut edits: Vec<(usize, usize, String)>) -> usize {
        edits.sort_by_key(|e| (e.0, e.1));
        let len = self.rope.len_chars();
        let mut done: Vec<(usize, String, String)> = vec![];
        let mut until = 0;
        for (start, end, text) in edits {
            if start > end || end > len || start < until {
                continue;
            }
            let removed = self.rope.slice(start..end).to_string();
            if removed != text {
                done.push((start, removed, text));
                until = end;
            }
        }
        let n = done.len();
        if n > 0 {
            self.record_mapped(done);
        }
        n
    }

    /// Comment the touched lines with `open` (and `close` after the text, for languages that need it), or
    /// remove the comment if every line that has text is already a comment. It is one undo step.
    pub fn toggle_comment(&mut self, open: &str, close: &str) {
        let (l0, l1) = self.touched_lines();
        let lines: Vec<(usize, String)> = (l0..=l1)
            .map(|l| (self.line_start(l), self.line_text(l)))
            .collect();
        let used: Vec<&(usize, String)> =
            lines.iter().filter(|(_, t)| !t.trim().is_empty()).collect();
        if used.is_empty() {
            return;
        }
        let commented = |t: &str| {
            let t = t.trim();
            t.starts_with(open)
                && t.ends_with(close)
                && t.chars().count() >= open.chars().count() + close.chars().count()
        };
        let indent = |t: &str| t.chars().take_while(|c| c.is_whitespace()).count();
        let mut edits = vec![];
        if used.iter().all(|(_, t)| commented(t)) {
            for (start, text) in &used {
                let at = start + indent(text);
                let rest = &text[text
                    .char_indices()
                    .nth(indent(text))
                    .map_or(text.len(), |(i, _)| i)..];
                let mut cut = open.chars().count();
                if rest[open.len()..].starts_with(' ') {
                    cut += 1;
                }
                edits.push((
                    at,
                    rest.chars().take(cut).collect::<String>(),
                    String::new(),
                ));
                if !close.is_empty() {
                    let trimmed = text.trim_end();
                    let body = &trimmed[..trimmed.len() - close.len()];
                    let spaces = body.len() - body.trim_end_matches(' ').len();
                    let from = body.chars().count() - spaces.min(1);
                    // A single space before the closing mark goes with it.
                    edits.push((
                        start + from,
                        trimmed.chars().skip(from).collect(),
                        String::new(),
                    ));
                }
            }
        } else {
            let column = used.iter().map(|(_, t)| indent(t)).min().unwrap_or(0);
            for (start, text) in &used {
                edits.push((start + column, String::new(), format!("{open} ")));
                if !close.is_empty() {
                    edits.push((
                        start + text.trim_end().chars().count(),
                        String::new(),
                        format!(" {close}"),
                    ));
                }
            }
        }
        self.record_mapped(edits);
    }

    /// The bracket at the cursor, or just before it, and the bracket that closes or opens it.
    /// Brackets in strings and comments count too. It looks at most 50,000 chars far.
    pub fn bracket_pair(&self) -> Option<(usize, usize)> {
        const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
        let at = |i: usize| (i < self.rope.len_chars()).then(|| self.rope.char(i));
        let (from, c) = [Some(self.cursor), self.cursor.checked_sub(1)]
            .into_iter()
            .flatten()
            .find_map(|i| {
                at(i)
                    .filter(|c| PAIRS.iter().any(|&(o, k)| *c == o || *c == k))
                    .map(|c| (i, c))
            })?;
        let &(open, close) = PAIRS.iter().find(|&&(o, k)| c == o || c == k)?;
        let forward = c == open;
        let (mut depth, mut i) = (0usize, from);
        for _ in 0..50_000 {
            let ch = at(i)?;
            if ch == open {
                if forward { depth += 1 } else { depth -= 1 }
            } else if ch == close {
                if forward { depth -= 1 } else { depth += 1 }
            }
            if depth == 0 {
                return Some((from, i));
            }
            i = if forward { i + 1 } else { i.checked_sub(1)? };
        }
        None
    }

    /// Replace every match in the text, as one undo step. It returns the number of matches.
    pub fn replace_all(&mut self, query: &str, with: &str) -> usize {
        if query.is_empty() {
            return 0;
        }
        let fold = !query.chars().any(|c| c.is_ascii_uppercase());
        let needle = fold_ascii(query, fold);
        let len = query.chars().count();
        let mut matches = Vec::new();
        self.scan(&needle, fold, 0, self.len_chars(), |at| {
            matches.push((at, self.rope.slice(at..at + len).to_string()));
            true
        });
        let count = matches.len();
        if count > 0 {
            self.record_replace_all(EditText::Multiple {
                matches,
                inserted: with.to_string(),
            });
        }
        count
    }

    fn record_replace_all(&mut self, text: EditText) {
        let (cursor_before, anchor_before) = (self.cursor, self.anchor);
        self.apply_edit(&text, true);
        self.record(Edit {
            text,
            cursor_before,
            anchor_before,
            cursor_after: cursor_before,
        });
        self.finish_edit(cursor_before, None);
    }

    /// The matches of `re` in line `i` as char ranges. A match is never empty.
    /// The line break is not part of the line, so `$` matches at the end of the text.
    fn regex_line(&self, re: &Regex, i: usize) -> Vec<(usize, usize)> {
        let start = self.rope.line_to_char(i);
        let line = self.rope.line(i).to_string();
        let text = line.trim_end_matches(['\n', '\r']);
        let chars = |end: usize| start + text[..end].chars().count();
        re.find_iter(text)
            .filter(|m| !m.is_empty())
            .map(|m| (chars(m.start()), chars(m.end())))
            .collect()
    }

    /// Find the next match of `re`, as a char range. It works like `find`, but one line at a time.
    pub fn find_regex(&self, re: &Regex, from: usize, forward: bool) -> Option<(usize, usize)> {
        let from = from.min(self.rope.len_chars());
        let (line, lines) = (self.rope.char_to_line(from), self.rope.len_lines());
        if forward {
            // The first line only counts from `from`. After the last line, the search wraps.
            (line..lines)
                .chain(0..=line)
                .enumerate()
                .find_map(|(k, i)| {
                    self.regex_line(re, i)
                        .into_iter()
                        .find(|m| k > 0 || m.0 >= from)
                })
        } else {
            (0..=line)
                .rev()
                .chain((line..lines).rev())
                .enumerate()
                .find_map(|(k, i)| {
                    self.regex_line(re, i)
                        .into_iter()
                        .rev()
                        .find(|m| k > 0 || m.0 < from)
                })
        }
    }

    /// Replace the selection if it is a match of `re`. `$1` in `with` is group 1.
    pub fn replace_match_regex(&mut self, re: &Regex, with: &str) -> bool {
        let Some(selected) = self.selected_text() else {
            return false;
        };
        let Some(caps) = re.captures(&selected) else {
            return false;
        };
        let whole = caps.get(0).expect("group 0 always exists");
        if whole.is_empty() || whole.len() != selected.len() {
            return false;
        }
        let mut text = String::new();
        caps.expand(with, &mut text);
        self.group_open = false;
        self.insert_str(&text);
        self.group_open = false;
        true
    }

    /// Replace every match of `re`, as one undo step. It returns the number of matches.
    pub fn replace_all_regex(&mut self, re: &Regex, with: &str) -> usize {
        let mut matches = vec![];
        for i in 0..self.rope.len_lines() {
            let start = self.rope.line_to_char(i);
            let line = self.rope.line(i).to_string();
            let text = line.trim_end_matches(['\n', '\r']);
            for caps in re.captures_iter(text) {
                let m = caps.get(0).expect("group 0 always exists");
                if m.is_empty() {
                    continue;
                }
                let mut inserted = String::new();
                caps.expand(with, &mut inserted);
                let at = start + text[..m.start()].chars().count();
                matches.push((at, m.as_str().to_string(), inserted));
            }
        }
        let count = matches.len();
        if count > 0 {
            self.record_replace_all(EditText::Mapped(matches));
        }
        count
    }

    pub fn undo(&mut self) {
        let Some(edit) = self.undo.pop() else { return };
        self.apply_edit(&edit.text, false);
        self.cursor = edit.cursor_before;
        self.anchor = edit.anchor_before;
        self.redo.push(edit);
        self.history_moved();
    }

    pub fn redo(&mut self) {
        let Some(edit) = self.redo.pop() else { return };
        self.apply_edit(&edit.text, true);
        self.cursor = edit.cursor_after;
        self.anchor = None;
        self.undo.push(edit);
        self.history_moved();
    }

    fn history_moved(&mut self) {
        self.group_open = false;
        self.goal_col = self.line_col().1;
    }

    fn apply_edit(&mut self, text: &EditText, forward: bool) {
        let mut apply = |at, removed: &str, inserted: &str| {
            let (remove, insert) = if forward {
                (removed, inserted)
            } else {
                (inserted, removed)
            };
            self.splice(at, remove.chars().count(), insert);
        };
        match text {
            EditText::Single(s) => apply(s.at, &s.removed, &s.inserted),
            EditText::Mapped(matches) => {
                let apply_match = |(at, removed, inserted): &(usize, String, String)| {
                    apply(*at, removed, inserted)
                };
                if forward {
                    matches.iter().rev().for_each(apply_match);
                } else {
                    matches.iter().for_each(apply_match);
                }
            }
            EditText::Multiple { matches, inserted } => {
                let apply_match = |(at, removed): &(usize, String)| apply(*at, removed, inserted);
                if forward {
                    matches.iter().rev().for_each(apply_match);
                } else {
                    matches.iter().for_each(apply_match);
                }
            }
        }
        self.version += 1;
    }

    fn record(&mut self, edit: Edit) {
        self.redo.clear();
        if self.saved_at.is_some_and(|n| n > self.undo.len()) {
            self.saved_at = None;
        }
        self.undo.push(edit);
    }

    fn splice(&mut self, at: usize, remove_len: usize, insert: &str) {
        self.extras.clear(); // a multi-cursor edit takes them out first and sets them again
        let end = at + remove_len;
        let len = insert.chars().count();
        if let Some(track) = &mut self.tracked {
            track.range = Some(match track.range {
                None => (at, end, at + len),
                Some((start, old_end, new_end)) => {
                    // Above the changed range, a position moves by the length of the edit.
                    // After the changed range, an offset is the same in both versions.
                    (
                        start.min(at),
                        old_end + end.saturating_sub(new_end),
                        new_end.max(end) - remove_len + len,
                    )
                }
            });
        }
        self.rope.remove(at..at + remove_len);
        self.rope.insert(at, insert);
        let shift = |p: usize| {
            if p < at {
                p
            } else if p <= end {
                at + len
            } else {
                p - remove_len + len
            }
        };
        for (_, c) in &mut self.other_cursors {
            let pos = shift(c.pos);
            if pos != c.pos {
                c.goal_col = pos - self.rope.line_to_char(self.rope.char_to_line(pos));
            }
            c.pos = pos;
            c.anchor = c.anchor.map(shift);
        }
    }

    /// Replace the chars in `start..end` with `ins`, move the cursor after it, and record the edit.
    fn replace_range(&mut self, start: usize, end: usize, ins: &str) {
        if start == end && ins.is_empty() {
            self.anchor = None;
            return;
        }
        let removed = self.rope.slice(start..end).to_string();
        let (cursor_before, anchor_before) = (self.cursor, self.anchor);
        let plain = self.selection().is_none();
        self.version += 1;
        self.splice(start, end - start, ins);
        self.cursor = start + ins.chars().count();
        self.anchor = None;
        let merged = plain
            && self.group_open
            && self.undo.last_mut().is_some_and(|edit| {
                let EditText::Single(last) = &mut edit.text else {
                    return false;
                };
                let typed = removed.is_empty()
                    && last.removed.is_empty()
                    && last.at + last.inserted.chars().count() == start;
                let back = ins.is_empty() && last.inserted.is_empty() && end == last.at;
                let del = ins.is_empty() && last.inserted.is_empty() && start == last.at;
                if typed {
                    last.inserted.push_str(ins);
                } else if back {
                    last.removed.insert_str(0, &removed);
                    last.at = start;
                } else if del {
                    last.removed.push_str(&removed);
                }
                let hit = typed || back || del;
                if hit {
                    edit.cursor_after = self.cursor;
                }
                hit
            });
        if !merged {
            self.record(Edit {
                text: EditText::Single(Splice {
                    at: start,
                    removed,
                    inserted: ins.to_string(),
                }),
                cursor_before,
                anchor_before,
                cursor_after: self.cursor,
            });
        }
        self.group_open = true;
        self.goal_col = self.line_col().1;
    }

    // ----- movement (`select` extends the selection) -----

    fn move_to(&mut self, pos: usize, select: bool) {
        self.group_open = false;
        if !select {
            self.anchor = None;
        } else if self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
        self.cursor = pos.min(self.rope.len_chars());
    }

    fn move_h(&mut self, pos: usize, select: bool) {
        self.move_to(pos, select);
        self.goal_col = self.line_col().1;
    }

    fn move_v(&mut self, line: usize, select: bool) {
        let line = line.min(self.line_count() - 1);
        let col = self.goal_col.min(self.line_len(line));
        self.move_to(self.line_start(line) + col, select);
    }

    pub fn left(&mut self, select: bool) {
        let prev = self.cursor.saturating_sub(1);
        self.move_h(prev - usize::from(self.splits_crlf(prev)), select);
    }
    pub fn right(&mut self, select: bool) {
        let next = self.cursor + 1;
        self.move_h(next + usize::from(self.splits_crlf(next)), select);
    }
    pub fn up(&mut self, select: bool) {
        let line = self.line_col().0;
        if line == 0 {
            self.move_h(0, select);
        } else {
            self.move_v(line - 1, select);
        }
    }
    pub fn down(&mut self, select: bool) {
        let line = self.line_col().0;
        if line + 1 >= self.line_count() {
            self.move_h(self.rope.len_chars(), select);
        } else {
            self.move_v(line + 1, select);
        }
    }
    pub fn word_left(&mut self, select: bool) {
        self.move_h(self.word_left_pos(), select);
    }
    pub fn word_right(&mut self, select: bool) {
        self.move_h(self.word_right_pos(), select);
    }
    pub fn select_all(&mut self) {
        self.move_h(0, false);
        self.move_h(self.rope.len_chars(), true);
    }

    /// Skip spaces, then skip one run of chars of the same class.
    fn word_left_pos(&self) -> usize {
        let mut p = self.cursor;
        while p > 0 && class(self.rope.char(p - 1)) == Class::Space {
            p -= 1;
        }
        if p > 0 {
            let c = class(self.rope.char(p - 1));
            while p > 0 && class(self.rope.char(p - 1)) == c {
                p -= 1;
            }
        }
        p
    }
    fn word_right_pos(&self) -> usize {
        let (mut p, n) = (self.cursor, self.rope.len_chars());
        while p < n && class(self.rope.char(p)) == Class::Space {
            p += 1;
        }
        if p < n {
            let c = class(self.rope.char(p));
            while p < n && class(self.rope.char(p)) == c {
                p += 1;
            }
        }
        p
    }
    pub fn home(&mut self) {
        let start = self.line_start(self.line_col().0);
        self.move_h(start, false);
    }
    pub fn end(&mut self) {
        let line = self.line_col().0;
        self.move_h(self.line_start(line) + self.line_len(line), false);
    }

    /// Place the cursor at a line and column. Both values are clamped. Used by the mouse.
    pub fn set_cursor_at(&mut self, line: usize, col: usize, select: bool) {
        let line = line.min(self.line_count() - 1);
        self.move_h(self.line_start(line) + col.min(self.line_len(line)), select);
    }
}

/// Lower case ASCII letters if `fold` is set. The byte length does not change.
fn fold_ascii(s: &str, fold: bool) -> String {
    if fold {
        s.to_ascii_lowercase()
    } else {
        s.to_string()
    }
}
