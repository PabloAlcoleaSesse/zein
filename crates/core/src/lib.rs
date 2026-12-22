//! Text engine: a rope-backed buffer with a cursor and an optional selection.
//! Positions are char indices. Lines and columns count chars.

use ropey::Rope;
use std::{
    fs::{self, File},
    io::{self, BufWriter},
    path::{Path, PathBuf},
};

pub struct Buffer {
    rope: Rope,
    pub path: Option<PathBuf>,
    cursor: usize,
    anchor: Option<usize>,
    goal_col: usize,
    dirty: bool,
}

impl Buffer {
    pub fn from_str(s: &str) -> Self {
        Self {
            rope: Rope::from_str(s),
            path: None,
            cursor: 0,
            anchor: None,
            goal_col: 0,
            dirty: false,
        }
    }

    /// Open a file. A missing file gives an empty buffer that saves to `path`.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut b = match File::open(path) {
            Ok(f) => Self {
                rope: Rope::from_reader(io::BufReader::new(f))?,
                ..Self::from_str("")
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::from_str(""),
            Err(e) => return Err(e),
        };
        b.path = Some(path.to_path_buf());
        Ok(b)
    }

    pub fn save(&mut self) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "buffer has no file name"))?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        self.rope.write_to(BufWriter::new(File::create(path)?))?;
        self.dirty = false;
        Ok(())
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }
    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }
    pub fn line_text(&self, line: usize) -> String {
        let mut s = self.rope.line(line).to_string();
        s.truncate(s.trim_end_matches(['\n', '\r']).len());
        s
    }
    fn line_len(&self, line: usize) -> usize {
        self.line_text(line).chars().count()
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

    // ----- editing -----

    pub fn insert_str(&mut self, s: &str) {
        self.delete_selection();
        self.rope.insert(self.cursor, s);
        self.cursor += s.chars().count();
        self.edited();
    }

    pub fn backspace(&mut self) {
        if !self.delete_selection() && self.cursor > 0 {
            self.rope.remove(self.cursor - 1..self.cursor);
            self.cursor -= 1;
            self.edited();
        }
    }

    pub fn delete_forward(&mut self) {
        if !self.delete_selection() && self.cursor < self.rope.len_chars() {
            self.rope.remove(self.cursor..self.cursor + 1);
            self.edited();
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.rope.remove(s..e);
        self.cursor = s;
        self.anchor = None;
        self.edited();
        true
    }

    fn edited(&mut self) {
        self.dirty = true;
        self.goal_col = self.line_col().1;
    }

    // ----- movement (`select` extends the selection) -----

    fn move_to(&mut self, pos: usize, select: bool) {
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
        self.move_h(self.cursor.saturating_sub(1), select);
    }
    pub fn right(&mut self, select: bool) {
        self.move_h(self.cursor + 1, select);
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
