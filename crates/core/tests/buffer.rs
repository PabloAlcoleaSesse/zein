use zein_core::Buffer;

#[cfg(unix)]
#[test]
fn save_replaces_the_target_atomically_and_preserves_its_link_and_mode() {
    use std::{
        fs,
        io::Read,
        os::unix::fs::{PermissionsExt, symlink},
    };

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.txt");
    let link = dir.path().join("link.txt");
    fs::write(&target, "old").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    symlink("target.txt", &link).unwrap();
    let mut previous = fs::File::open(&target).unwrap();
    let mut buffer = Buffer::open(&link).unwrap();
    buffer.select_all();
    buffer.paste("new");
    buffer.save().unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "new");
    assert_eq!(
        fs::read_link(&link).unwrap(),
        std::path::Path::new("target.txt")
    );
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let mut old = String::new();
    previous.read_to_string(&mut old).unwrap();
    assert_eq!(old, "old");
}

#[test]
fn enter_keeps_crlf_endings() {
    let mut buffer = Buffer::from_str("abc\r\ndef\r\n");
    buffer.end();
    buffer.insert_newline("    ");
    assert_eq!(buffer.text(), "abc\r\n\r\ndef\r\n");
}

#[test]
fn line_edits_and_movement_keep_crlf_pairs() {
    let mut buffer = Buffer::from_str("abc\r\ndef\r\nlast");
    buffer.select(0, 8);
    buffer.indent_lines(" ");
    assert_eq!(buffer.text(), " abc\r\n def\r\nlast");
    buffer.undo();
    buffer.set_cursor_at(0, 3, false);
    buffer.right(false);
    assert_eq!(buffer.line_col(), (1, 0));
    buffer.backspace();
    assert_eq!(buffer.text(), "abcdef\r\nlast");
    buffer.undo();
    buffer.move_lines_up();
    assert_eq!(buffer.text(), "def\r\nabc\r\nlast");
    buffer.duplicate_lines();
    assert_eq!(buffer.text(), "def\r\ndef\r\nabc\r\nlast");
}

#[test]
fn find_and_replace_across_line_breaks() {
    let original = "éA\nβ\nA\nβ\n";
    let mut b = Buffer::from_str(original);
    assert_eq!(b.find("a\nβ", 0, true), Some((1, 4)));
    assert_eq!(b.find("a\nβ", 0, false), Some((5, 8)));
    assert_eq!(b.replace_all("a\nβ", "x\n"), 2);
    assert_eq!(b.text(), "éx\n\nx\n\n");
    b.undo();
    assert_eq!(b.text(), original);
    b.redo();
    assert_eq!(b.text(), "éx\n\nx\n\n");
}

#[test]
fn replace_all_does_not_replace_overlapping_matches_at_chunk_edges() {
    let prefix = "é".repeat(449);
    let run = "a".repeat(6000);
    let mut b = Buffer::from_str(&format!("{prefix}{run}"));
    assert_eq!(b.replace_all("aaa", "x"), 2000);
    assert_eq!(b.text(), format!("{prefix}{}", "x".repeat(2000)));
}

#[test]
fn pending_text_change_combines_edits_and_respects_utf16_and_crlf() {
    let mut b = Buffer::from_str("😀 ab\r\nend");
    b.track_text_changes();
    b.set_cursor_at(0, 3, false);
    b.insert_str("X");
    b.select(6, 7); // Remove LF, leaving CR in place.
    b.backspace();
    let change = b.take_text_change().unwrap();
    assert_eq!(change.start, (0, 4));
    assert_eq!(change.end, (1, 0));
    assert_eq!(change.text, "Xb\r");
    assert!(b.take_text_change().is_none());
    b.undo();
    let change = b.take_text_change().unwrap();
    assert_eq!((change.start, change.end), ((1, 0), (1, 0)));
    assert_eq!(change.text, "\n");
}

fn buf(s: &str) -> Buffer {
    Buffer::from_str(s)
}

#[test]
fn typing_inserts_at_cursor_and_marks_dirty() {
    let mut b = buf("");
    b.insert_str("héllo");
    b.insert_str("\nx");
    assert_eq!(b.text(), "héllo\nx");
    assert_eq!(b.line_col(), (1, 1));
    assert!(b.is_dirty());
}

#[test]
fn backspace_and_delete() {
    let mut b = buf("abc");
    b.end();
    b.backspace();
    assert_eq!(b.text(), "ab");
    b.home();
    b.delete_forward();
    assert_eq!(b.text(), "b");
    b.backspace(); // at start: no-op
    assert_eq!(b.text(), "b");
}

#[test]
fn vertical_move_keeps_goal_column() {
    let mut b = buf("abcdef\nab\nabcdef");
    b.set_cursor_at(0, 5, false);
    b.down(false);
    assert_eq!(b.line_col(), (1, 2)); // clamped
    b.down(false);
    assert_eq!(b.line_col(), (2, 5)); // goal column restored
}

#[test]
fn shift_move_selects_and_typing_replaces() {
    let mut b = buf("hello world");
    for _ in 0..5 {
        b.right(true);
    }
    assert_eq!(b.selection(), Some((0, 5)));
    b.insert_str("bye");
    assert_eq!(b.text(), "bye world");
    assert_eq!(b.selection(), None);
}

#[test]
fn backspace_deletes_selection() {
    let mut b = buf("hello");
    b.right(false);
    b.right(true);
    b.right(true);
    b.backspace();
    assert_eq!(b.text(), "hlo");
}

#[test]
fn line_helpers_strip_newline() {
    let b = buf("one\ntwo\n");
    assert_eq!(b.line_text(0), "one");
    assert_eq!(b.line_count(), 3);
    assert_eq!(b.line_start(1), 4);
}

#[test]
fn save_and_open_roundtrip() {
    let dir = std::env::temp_dir().join(format!("zein-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.txt");
    let mut b = Buffer::open(&path).unwrap(); // missing file = empty buffer
    b.insert_str("data\n");
    b.save().unwrap();
    assert!(!b.is_dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "data\n");
    assert_eq!(Buffer::open(&path).unwrap().text(), "data\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undo_and_redo_restore_text_and_cursor() {
    let mut b = buf("abc");
    b.end();
    b.insert_str("\n");
    b.insert_str("x");
    b.undo();
    assert_eq!(b.text(), "abc"); // typing in one run is one step
    assert_eq!(b.line_col(), (0, 3));
    b.redo();
    assert_eq!(b.text(), "abc\nx");
    assert_eq!(b.line_col(), (1, 1));
}

#[test]
fn moving_the_cursor_starts_a_new_undo_step() {
    let mut b = buf("");
    b.insert_str("a");
    b.insert_str("b");
    b.left(false);
    b.insert_str("X");
    b.undo();
    assert_eq!(b.text(), "ab");
    b.undo();
    assert_eq!(b.text(), "");
}

#[test]
fn undo_restores_a_deleted_selection() {
    let mut b = buf("hello world");
    for _ in 0..5 {
        b.right(true);
    }
    b.insert_str("bye");
    b.undo();
    assert_eq!(b.text(), "hello world");
    assert_eq!(b.selection(), Some((0, 5)));
}

#[test]
fn repeated_backspace_is_one_undo_step() {
    let mut b = buf("abcd");
    b.end();
    b.backspace();
    b.backspace();
    assert_eq!(b.text(), "ab");
    b.undo();
    assert_eq!(b.text(), "abcd");
    assert_eq!(b.line_col(), (0, 4));
}

#[test]
fn new_edit_clears_redo_and_undo_tracks_dirty() {
    let mut b = buf("a");
    b.end();
    b.insert_str("b");
    b.undo();
    b.insert_str("c");
    b.redo(); // nothing to redo
    assert_eq!(b.text(), "ac");
    let mut c = buf("a");
    c.end();
    c.insert_str("b");
    c.undo();
    assert!(!c.is_dirty());
}

#[test]
fn select_all_selects_the_whole_text() {
    let mut b = buf("one\ntwo");
    b.select_all();
    assert_eq!(b.selection(), Some((0, 7)));
    b.insert_str("x");
    assert_eq!(b.text(), "x");
}

#[test]
fn word_right_and_left_move_by_word() {
    let mut b = buf("foo_bar  baz.qux\nnext");
    let mut stops = vec![];
    for _ in 0..6 {
        b.word_right(false);
        stops.push(b.line_col());
    }
    assert_eq!(stops, [(0, 7), (0, 12), (0, 13), (0, 16), (1, 4), (1, 4)]);
    let mut back = vec![];
    for _ in 0..3 {
        b.word_left(false);
        back.push(b.line_col());
    }
    assert_eq!(back, [(1, 0), (0, 13), (0, 12)]);
}

#[test]
fn word_move_with_shift_selects() {
    let mut b = buf("hello world");
    b.word_right(true);
    assert_eq!(b.selection(), Some((0, 5)));
    b.word_right(true);
    assert_eq!(b.selection(), Some((0, 11)));
}

#[test]
fn delete_word_left_removes_one_word_and_is_undoable() {
    let mut b = buf("hello big world");
    b.end();
    b.delete_word_left();
    assert_eq!(b.text(), "hello big ");
    b.delete_word_left();
    assert_eq!(b.text(), "hello ");
    b.undo();
    assert_eq!(b.text(), "hello big world");
}

#[test]
fn delete_word_left_deletes_a_selection_first() {
    let mut b = buf("abc def");
    b.word_right(true);
    b.delete_word_left();
    assert_eq!(b.text(), " def");
}

#[test]
fn selected_text_returns_the_selection() {
    let mut b = buf("héllo\nworld");
    assert_eq!(b.selected_text(), None);
    b.right(false);
    b.right(true);
    b.right(true);
    assert_eq!(b.selected_text().as_deref(), Some("él"));
    b.select_all();
    assert_eq!(b.selected_text().as_deref(), Some("héllo\nworld"));
}

#[test]
fn paste_is_its_own_undo_step() {
    let mut b = buf("");
    b.insert_str("a");
    b.paste("xyz");
    b.insert_str("b");
    assert_eq!(b.text(), "axyzb");
    b.undo();
    assert_eq!(b.text(), "axyz");
    b.undo();
    assert_eq!(b.text(), "a");
}

#[test]
fn paste_replaces_the_selection() {
    let mut b = buf("hello world");
    b.word_right(true);
    b.paste("bye");
    assert_eq!(b.text(), "bye world");
    b.undo();
    assert_eq!(b.text(), "hello world");
}

// ----- line edits -----

#[test]
fn duplicate_line_copies_below_and_moves_cursor_to_the_copy() {
    let mut b = buf("a\nb\nc");
    b.set_cursor_at(1, 1, false);
    b.duplicate_lines();
    assert_eq!(b.text(), "a\nb\nb\nc");
    assert_eq!(b.line_col(), (2, 1));
    b.undo();
    assert_eq!(b.text(), "a\nb\nc");
    assert_eq!(b.line_col(), (1, 1));
}

#[test]
fn duplicate_works_on_the_last_line_and_on_a_selection() {
    let mut b = buf("a");
    b.duplicate_lines();
    assert_eq!(b.text(), "a\na");
    let mut b = buf("a\nb\nc");
    b.set_cursor_at(0, 0, false);
    b.set_cursor_at(1, 1, true);
    b.duplicate_lines();
    assert_eq!(b.text(), "a\nb\na\nb\nc");
    assert_eq!(b.selected_text().as_deref(), Some("a\nb"));
}

#[test]
fn move_lines_down_and_up() {
    let mut b = buf("a\nb\nc");
    b.move_lines_down();
    assert_eq!(b.text(), "b\na\nc");
    assert_eq!(b.line_col(), (1, 0));
    b.move_lines_down();
    b.move_lines_down(); // last line: no-op
    assert_eq!(b.text(), "b\nc\na");
    b.move_lines_up();
    assert_eq!(b.text(), "b\na\nc");
    b.undo();
    assert_eq!(b.text(), "b\nc\na");
}

#[test]
fn move_up_at_top_and_down_at_a_final_newline_do_nothing() {
    let mut b = buf("a\nb");
    b.move_lines_up();
    assert_eq!(b.text(), "a\nb");
    let mut b = buf("a\nb\n");
    b.set_cursor_at(1, 0, false);
    b.move_lines_down();
    assert_eq!(b.text(), "a\nb\n");
}

#[test]
fn move_a_selection_of_lines_keeps_the_selection() {
    let mut b = buf("a\nb\nc\nd");
    b.set_cursor_at(1, 0, false);
    b.set_cursor_at(2, 1, true);
    b.move_lines_down();
    assert_eq!(b.text(), "a\nd\nb\nc");
    assert_eq!(b.selected_text().as_deref(), Some("b\nc"));
    b.move_lines_up();
    assert_eq!(b.text(), "a\nb\nc\nd");
    assert_eq!(b.selected_text().as_deref(), Some("b\nc"));
}

#[test]
fn indent_and_unindent_selected_lines() {
    let mut b = buf("a\nb\nc");
    b.set_cursor_at(0, 0, false);
    b.set_cursor_at(2, 0, true); // the end sits at column 0, so line c is left out
    b.indent_lines("  ");
    assert_eq!(b.text(), "  a\n  b\nc");
    assert_eq!(b.selection(), Some((2, 8)));
    b.undo();
    assert_eq!(b.text(), "a\nb\nc");

    let mut b = buf("    a\n  b\n\tc");
    b.select_all();
    b.unindent_lines(4);
    assert_eq!(b.text(), "a\nb\nc");
}

#[test]
fn indent_moves_the_cursor_with_the_text_and_unindent_clamps_it() {
    let mut b = buf("ab");
    b.set_cursor_at(0, 1, false);
    b.indent_lines("    ");
    assert_eq!(b.line_col(), (0, 5));
    b.set_cursor_at(0, 2, false);
    b.unindent_lines(4);
    assert_eq!(b.text(), "ab");
    assert_eq!(b.line_col(), (0, 0));
    b.unindent_lines(4); // nothing to remove: no undo step
    b.undo(); // so this undoes the first unindent
    assert_eq!(b.text(), "    ab");
}

// ----- find and replace -----

#[test]
fn find_forward_and_backward_with_wrap() {
    let b = buf("foo bar\nfoo baz\nbar");
    assert_eq!(b.find("foo", 0, true), Some((0, 3)));
    assert_eq!(b.find("foo", 1, true), Some((8, 11)));
    assert_eq!(b.find("foo", 9, true), Some((0, 3))); // wraps
    assert_eq!(b.find("bar", 0, false), Some((16, 19))); // wraps backwards
    assert_eq!(b.find("foo", 8, false), Some((0, 3)));
    assert_eq!(b.find("zzz", 0, true), None);
    assert_eq!(b.find("", 0, true), None);
}

#[test]
fn find_uses_smart_case() {
    let b = buf("Hello hello");
    assert_eq!(b.find("hello", 0, true), Some((0, 5))); // lower case query ignores case
    assert_eq!(b.find("Hello", 1, true), Some((0, 5))); // upper case query matches case: wraps
    assert_eq!(b.find("HELLO", 0, true), None);
}

#[test]
fn find_counts_chars_not_bytes() {
    let b = buf("héé x\nñ x");
    assert_eq!(b.find("x", 0, true), Some((4, 5)));
    assert_eq!(b.find("x", 5, true), Some((8, 9)));
}

#[test]
fn replace_all_is_one_undo_step() {
    let mut b = buf("a foo\nfoo foo\n");
    assert_eq!(b.replace_all("foo", "x"), 3);
    assert_eq!(b.text(), "a x\nx x\n");
    b.undo();
    assert_eq!(b.text(), "a foo\nfoo foo\n");
    assert_eq!(b.replace_all("nope", "x"), 0);
    assert!(!b.is_dirty());
}

#[test]
fn replace_match_replaces_only_a_selected_match() {
    let mut b = buf("one two one");
    b.select(0, 3);
    assert!(b.replace_match("one", "1"));
    assert_eq!(b.text(), "1 two one");
    assert!(!b.replace_match("one", "1")); // the cursor is not on a match now
}

#[test]
fn select_sets_the_selection() {
    let mut b = buf("hello");
    b.select(1, 4);
    assert_eq!(b.selected_text().as_deref(), Some("ell"));
    assert_eq!(b.line_col(), (0, 4));
}

#[test]
fn find_sees_matches_at_every_offset_even_across_chunk_borders() {
    for offset in (0..4000).step_by(13) {
        let pad = offset % 7; // a few multi-byte chars shift the byte and char offsets
        let text = format!(
            "{}{}Xyz{}",
            "é".repeat(pad),
            "a".repeat(offset),
            "b".repeat(3000)
        );
        let at = pad + offset;
        let b = buf(&text);
        assert_eq!(
            b.find("Xyz", 0, true),
            Some((at, at + 3)),
            "forward, offset {offset}"
        );
        assert_eq!(
            b.find("xyz", 0, true),
            Some((at, at + 3)),
            "ignore case, offset {offset}"
        );
        assert_eq!(
            b.find("Xyz", text.chars().count(), false),
            Some((at, at + 3)),
            "backward, offset {offset}"
        );
        assert_eq!(
            b.find("Xyz", at + 1, true),
            Some((at, at + 3)),
            "wrap, offset {offset}"
        );
        assert_eq!(b.find("xyZ", 0, true), None, "case match, offset {offset}");
    }
}

// ----- auto indent and bracket pairs -----

#[test]
fn newline_keeps_the_indent_of_the_line() {
    let mut b = buf("    foo");
    b.end();
    b.insert_newline("    ");
    assert_eq!(b.text(), "    foo\n    ");
    assert_eq!(b.line_col(), (1, 4));
    let mut b = buf("\tfoo");
    b.end();
    b.insert_newline("    ");
    assert_eq!(b.text(), "\tfoo\n\t");
}

#[test]
fn newline_after_an_open_bracket_adds_one_indent() {
    let mut b = buf("fn x() {");
    b.end();
    b.insert_newline("    ");
    assert_eq!(b.text(), "fn x() {\n    ");
    assert_eq!(b.line_col(), (1, 4));
}

#[test]
fn newline_between_brackets_opens_a_block_in_one_undo_step() {
    let mut b = buf("  {}");
    b.set_cursor_at(0, 3, false);
    b.insert_newline("  ");
    assert_eq!(b.text(), "  {\n    \n  }");
    assert_eq!(b.line_col(), (1, 4));
    b.undo();
    assert_eq!(b.text(), "  {}");
    assert_eq!(b.line_col(), (0, 3));
}

#[test]
fn newline_replaces_the_selection() {
    let mut b = buf("ab cd");
    b.select(2, 5);
    b.insert_newline("  ");
    assert_eq!(b.text(), "ab\n");
}

#[test]
fn opening_bracket_adds_the_closing_one() {
    let mut b = buf("");
    b.type_char('(');
    assert_eq!(b.text(), "()");
    assert_eq!(b.line_col(), (0, 1));
    b.type_char('a');
    b.type_char(')'); // skips over the closing bracket
    assert_eq!(b.text(), "(a)");
    assert_eq!(b.line_col(), (0, 3));
    b.type_char(')'); // nothing to skip: it is inserted
    assert_eq!(b.text(), "(a))");
}

#[test]
fn no_pair_before_a_word_char() {
    let mut b = buf("x");
    b.type_char('[');
    assert_eq!(b.text(), "[x");
}

#[test]
fn quotes_pair_only_outside_words() {
    let mut b = buf("");
    b.type_char('"');
    assert_eq!(b.text(), "\"\"");
    b.type_char('"'); // skips
    assert_eq!(b.text(), "\"\"");
    assert_eq!(b.line_col(), (0, 2));
    let mut b = buf("don");
    b.end();
    b.type_char('\''); // an apostrophe in a word
    assert_eq!(b.text(), "don'");
}

#[test]
fn a_bracket_wraps_the_selection() {
    let mut b = buf("abc");
    b.select_all();
    b.type_char('(');
    assert_eq!(b.text(), "(abc)");
    assert_eq!(b.selected_text().as_deref(), Some("abc"));
    b.type_char('{');
    assert_eq!(b.text(), "({abc})");
}

#[test]
fn backspace_inside_an_empty_pair_deletes_both() {
    let mut b = buf("");
    b.type_char('{');
    b.backspace();
    assert_eq!(b.text(), "");
    let mut b = buf("(x)");
    b.set_cursor_at(0, 1, false);
    b.backspace(); // not an empty pair
    assert_eq!(b.text(), "x)");
}

#[test]
fn version_changes_with_every_edit_and_undo() {
    let mut b = buf("a");
    let v0 = b.version();
    b.insert_str("b");
    let v1 = b.version();
    b.undo();
    assert!(v0 != v1 && b.version() != v1 && b.version() != v0);
    let v = b.version();
    b.left(false);
    assert_eq!(b.version(), v); // moving does not change the text
}

#[test]
fn regex_find_forward_and_backward_with_wrap() {
    let b = buf("foo1 bar\nfoo22 baz\nbar");
    let re = zein_core::regex(r"foo\d+").unwrap();
    assert_eq!(b.find_regex(&re, 0, true), Some((0, 4)));
    assert_eq!(b.find_regex(&re, 1, true), Some((9, 14)));
    assert_eq!(b.find_regex(&re, 15, true), Some((0, 4))); // wraps
    assert_eq!(b.find_regex(&re, 9, false), Some((0, 4)));
    assert_eq!(b.find_regex(&re, 0, false), Some((9, 14))); // wraps backwards
    assert_eq!(
        b.find_regex(&zein_core::regex("zzz").unwrap(), 0, true),
        None
    );
}

#[test]
fn regex_find_matches_one_line_at_a_time_and_counts_chars() {
    let b = buf("héé x\nñ x");
    let re = zein_core::regex("^ñ|x$").unwrap();
    assert_eq!(b.find_regex(&re, 0, true), Some((4, 5)));
    assert_eq!(b.find_regex(&re, 5, true), Some((6, 7)));
}

#[test]
fn regex_uses_smart_case_and_ignores_escapes() {
    let b = buf("Hello hello aX");
    assert_eq!(
        b.find_regex(&zein_core::regex("hel+o").unwrap(), 1, true),
        Some((6, 11))
    );
    assert_eq!(
        b.find_regex(&zein_core::regex("Hel+o").unwrap(), 1, true),
        Some((0, 5))
    ); // wraps
    assert_eq!(
        b.find_regex(&zein_core::regex("HEL+O").unwrap(), 0, true),
        None
    );
    assert_eq!(
        b.find_regex(&zein_core::regex(r"\Dx").unwrap(), 0, true),
        Some((12, 14))
    );
}

#[test]
fn regex_rejects_a_bad_pattern() {
    assert!(zein_core::regex("(").is_err());
}

#[test]
fn regex_skips_empty_matches() {
    let mut b = buf("abc");
    let re = zein_core::regex("x*").unwrap();
    assert_eq!(b.find_regex(&re, 0, true), None);
    assert_eq!(b.replace_all_regex(&re, "-"), 0);
    assert_eq!(b.text(), "abc");
}

#[test]
fn regex_replace_all_uses_groups_and_is_one_undo_step() {
    let mut b = buf("a1 b2\nc3");
    let re = zein_core::regex(r"([a-z])(\d)").unwrap();
    assert_eq!(b.replace_all_regex(&re, "$2$1"), 3);
    assert_eq!(b.text(), "1a 2b\n3c");
    b.undo();
    assert_eq!(b.text(), "a1 b2\nc3");
    b.redo();
    assert_eq!(b.text(), "1a 2b\n3c");
}

#[test]
fn regex_replace_match_expands_groups_only_on_a_match() {
    let mut b = buf("key=value rest");
    b.select(0, 9);
    let re = zein_core::regex(r"(\w+)=(\w+)").unwrap();
    assert!(b.replace_match_regex(&re, "$2=$1"));
    assert_eq!(b.text(), "value=key rest");
    b.select(6, 9);
    assert!(!b.replace_match_regex(&re, "x")); // "key" alone is not a match
    assert_eq!(b.text(), "value=key rest");
}

#[test]
fn select_next_selects_the_word_then_the_next_match() {
    let mut b = buf("foo bar foo baz foo");
    b.set_cursor_at(0, 1, false);
    assert!(b.select_next());
    assert_eq!(b.selection(), Some((0, 3)));
    assert!(b.extra_selections().is_empty());
    assert!(b.select_next());
    assert_eq!(b.selection(), Some((8, 11)));
    assert_eq!(b.extra_selections(), [(0, 3)]);
    assert!(b.select_next());
    assert_eq!(b.selection(), Some((16, 19)));
    assert_eq!(b.extra_selections(), [(0, 3), (8, 11)]);
    assert!(!b.select_next()); // every match is selected now
}

#[test]
fn select_next_is_case_sensitive_and_wraps() {
    let mut b = buf("Foo foo Foo");
    b.select(8, 11);
    assert!(b.select_next());
    assert_eq!(b.selection(), Some((0, 3))); // wraps, and skips `foo`
    assert_eq!(b.extra_selections(), [(8, 11)]);
}

#[test]
fn select_next_with_no_word_does_nothing() {
    let mut b = buf("a  b");
    b.set_cursor_at(0, 2, false);
    assert!(!b.select_next());
    assert_eq!(b.selection(), None);
}

#[test]
fn typing_edits_every_selection_as_one_undo_step() {
    let mut b = buf("foo bar foo baz foo");
    b.set_cursor_at(0, 1, false);
    for _ in 0..3 {
        b.select_next();
    }
    b.insert_str("x");
    assert_eq!(b.text(), "x bar x baz x");
    assert_eq!(b.cursor(), 13);
    assert_eq!(b.extra_selections(), [(1, 1), (7, 7)]);
    b.insert_str("y");
    assert_eq!(b.text(), "xy bar xy baz xy");
    b.undo();
    assert_eq!(b.text(), "x bar x baz x");
    b.undo();
    assert_eq!(b.text(), "foo bar foo baz foo");
    b.redo();
    assert_eq!(b.text(), "x bar x baz x");
}

#[test]
fn backspace_and_delete_work_at_every_cursor() {
    let mut b = buf("ab ab ab");
    b.set_cursor_at(0, 1, false);
    for _ in 0..3 {
        b.select_next();
    }
    b.insert_str("xy");
    assert_eq!(b.text(), "xy xy xy");
    b.backspace();
    assert_eq!(b.text(), "x x x");
    b.delete_forward(); // the carets are at the end of each `x`; the first two delete a space
    assert_eq!(b.text(), "xxx");
}

#[test]
fn another_edit_or_collapse_removes_the_extra_cursors() {
    let mut b = buf("foo foo\nz");
    b.set_cursor_at(0, 0, false);
    b.select_next();
    b.select_next();
    assert_eq!(b.extra_selections().len(), 1);
    b.collapse_cursors();
    assert!(b.extra_selections().is_empty());
    assert_eq!(b.selection(), Some((4, 7))); // the main selection stays
    b.select(0, 3);
    b.select_next();
    b.move_lines_down(); // an edit that is not a multi-cursor edit
    assert!(b.extra_selections().is_empty());
}

#[test]
fn tidy_removes_trailing_spaces_and_adds_the_final_newline_as_one_undo_step() {
    let mut b = Buffer::from_str("a  \n\tb\t \n\n  \nc");
    b.set_cursor_at(1, 1, false);
    assert_eq!(b.cursor(), 5);
    assert!(b.tidy(true, true));
    assert_eq!(b.text(), "a\n\tb\n\n\nc\n");
    assert_eq!(b.cursor(), 3, "the cursor stays after the tab");
    b.undo();
    assert_eq!(b.text(), "a  \n\tb\t \n\n  \nc");
    b.redo();
    assert_eq!(b.text(), "a\n\tb\n\n\nc\n");
}

#[test]
fn tidy_does_each_part_alone_and_does_nothing_when_the_text_is_clean() {
    let mut b = Buffer::from_str("a  \nb");
    assert!(b.tidy(true, false));
    assert_eq!(b.text(), "a\nb");
    assert!(b.tidy(false, true));
    assert_eq!(b.text(), "a\nb\n");
    let version = b.version();
    assert!(!b.tidy(true, true));
    assert_eq!(b.version(), version);
    assert!(
        !Buffer::from_str("").tidy(true, true),
        "an empty file stays empty"
    );
    let mut crlf = Buffer::from_str("a \r\nb");
    assert!(crlf.tidy(true, false));
    assert_eq!(crlf.text(), "a\r\nb");
}

#[test]
fn toggle_comment_adds_at_the_smallest_indent_and_skips_blank_lines() {
    let mut b = Buffer::from_str("fn a() {\n    x();\n\n      y();\n}\n");
    b.set_cursor_at(1, 0, false);
    b.set_cursor_at(3, 4, true);
    b.toggle_comment("//", "");
    assert_eq!(b.text(), "fn a() {\n    // x();\n\n    //   y();\n}\n");
    b.undo();
    assert_eq!(
        b.text(),
        "fn a() {\n    x();\n\n      y();\n}\n",
        "one undo step"
    );
}

#[test]
fn toggle_comment_removes_when_every_line_is_commented() {
    let mut b = Buffer::from_str("  // a\n  //b\n\n  # c\n");
    b.set_cursor_at(0, 0, false);
    b.set_cursor_at(1, 3, true);
    b.toggle_comment("//", "");
    assert_eq!(b.text(), "  a\n  b\n\n  # c\n");
    // One line that is not commented: comment all lines, even the commented ones.
    let mut b = Buffer::from_str("// a\nb\n");
    b.set_cursor_at(0, 0, false);
    b.set_cursor_at(1, 1, true);
    b.toggle_comment("//", "");
    assert_eq!(b.text(), "// // a\n// b\n");
}

#[test]
fn toggle_comment_keeps_the_cursor_in_its_text() {
    let mut b = Buffer::from_str("abc\n");
    b.set_cursor_at(0, 2, false);
    b.toggle_comment("#", "");
    assert_eq!((b.text().as_str(), b.cursor()), ("# abc\n", 4));
    b.toggle_comment("#", "");
    assert_eq!((b.text().as_str(), b.cursor()), ("abc\n", 2));
}

#[test]
fn toggle_comment_with_a_closing_mark_wraps_each_line() {
    let mut b = Buffer::from_str("a { color: red }\n  b\n");
    b.set_cursor_at(0, 0, false);
    b.set_cursor_at(1, 3, true);
    b.toggle_comment("/*", "*/");
    assert_eq!(b.text(), "/* a { color: red } */\n/*   b */\n");
    b.toggle_comment("/*", "*/");
    assert_eq!(b.text(), "a { color: red }\n  b\n");
}

#[test]
fn toggle_comment_on_an_empty_line_does_nothing() {
    let mut b = Buffer::from_str("\n\n");
    let v = b.version();
    b.toggle_comment("//", "");
    assert_eq!(b.version(), v);
}

#[test]
fn the_matching_bracket_is_found_across_lines_and_nesting() {
    let b = |text: &str, at: usize| {
        let mut b = Buffer::from_str(text);
        let (line, col) = {
            let before: String = text.chars().take(at).collect();
            (
                before.matches('\n').count(),
                before.rsplit('\n').next().unwrap().chars().count(),
            )
        };
        b.set_cursor_at(line, col, false);
        b
    };
    assert_eq!(b("f(a, (b))", 1).bracket_pair(), Some((1, 8)));
    assert_eq!(
        b("f(a, (b))", 9).bracket_pair(),
        Some((8, 1)),
        "the cursor after the bracket"
    );
    assert_eq!(b("f(a, (b))", 5).bracket_pair(), Some((5, 7)));
    assert_eq!(b("{\n  [1]\n}", 0).bracket_pair(), Some((0, 8)));
    assert_eq!(b("(a", 0).bracket_pair(), None, "no partner");
    assert_eq!(b("abc", 1).bracket_pair(), None);
    assert_eq!(b("a)(b", 1).bracket_pair(), None, "a closing bracket first");
}

#[test]
fn goto_char_moves_the_cursor_and_drops_the_selection() {
    let mut b = Buffer::from_str("abc\ndef\n");
    b.select(0, 2);
    b.goto_char(5);
    assert_eq!((b.cursor(), b.selection(), b.line_col()), (5, None, (1, 1)));
    b.goto_char(999);
    assert_eq!(b.cursor(), b.len_chars());
}

#[test]
fn edit_ranges_applies_server_edits_as_one_undo_step() {
    let mut b = Buffer::from_str("fn  main( ) {\n  x ;\n}\n");
    b.set_cursor_at(1, 3, false);
    // The edits come in any order. Positions are chars of the text before the edits.
    let n = b.edit_ranges(vec![
        (17, 19, ";".into()),
        (2, 4, " ".into()),
        (8, 11, "()".into()),
    ]);
    assert_eq!(n, 3);
    assert_eq!(b.text(), "fn main() {\n  x;\n}\n");
    assert_eq!(b.line_col(), (1, 3), "the cursor stays on its text");
    b.undo();
    assert_eq!(b.text(), "fn  main( ) {\n  x ;\n}\n");
    b.redo();
    assert_eq!(b.text(), "fn main() {\n  x;\n}\n");
}

#[test]
fn edit_ranges_skips_edits_that_change_nothing_and_ones_that_overlap() {
    let mut b = Buffer::from_str("abcdef");
    let v = b.version();
    assert_eq!(
        b.edit_ranges(vec![(1, 3, "bc".into()), (9, 12, "x".into())]),
        0,
        "no change, and out of range"
    );
    assert_eq!(b.version(), v);
    assert_eq!(
        b.edit_ranges(vec![(0, 3, "X".into()), (2, 5, "Y".into())]),
        1,
        "the second one overlaps the first"
    );
    assert_eq!(b.text(), "Xdef");
}
