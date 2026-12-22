use modeless_core::Buffer;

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
    let dir = std::env::temp_dir().join(format!("modeless-test-{}", std::process::id()));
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
