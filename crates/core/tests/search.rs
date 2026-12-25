use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use zein_core::search::{Hit, search};

fn project(name: &str, files: &[(&str, &[u8])]) -> (PathBuf, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("zein-search-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (n, c) in files {
        let p = dir.join(n);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, c).unwrap();
    }
    (dir, files.iter().map(|f| f.0.to_string()).collect())
}

fn run(dir: &Path, files: &[String], q: &str, max: usize) -> Vec<Hit> {
    let mut hits = vec![];
    search(dir, files, q, max, &AtomicBool::new(false), |h| {
        hits.push(h)
    });
    hits
}

#[test]
fn finds_lines_with_file_line_column_and_text() {
    let (dir, files) = project(
        "basic",
        &[
            ("a.txt", b"one\n  two foo\nthree"),
            ("src/b.rs", b"foo()\nbar foo foo\n"),
        ],
    );
    let hits = run(&dir, &files, "foo", 100);
    let got: Vec<_> = hits
        .iter()
        .map(|h| (h.path.as_str(), h.line, h.col, h.text.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("a.txt", 1, 6, "two foo"),
            ("src/b.rs", 0, 0, "foo()"),
            ("src/b.rs", 1, 4, "bar foo foo"),
        ]
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn smart_case() {
    let (dir, files) = project("case", &[("a.txt", b"Foo\nfoo\nFOO\n")]);
    assert_eq!(run(&dir, &files, "foo", 100).len(), 3);
    assert_eq!(run(&dir, &files, "Foo", 100).len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn columns_count_chars_and_text_may_be_non_ascii() {
    let (dir, files) = project("utf8", &[("a.txt", "héé x\n".as_bytes())]);
    let hits = run(&dir, &files, "x", 100);
    assert_eq!((hits[0].col, hits[0].text.as_str()), (4, "héé x"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn skips_binary_missing_and_huge_files() {
    let big = vec![b'a'; 3_000_000];
    let (dir, mut files) = project(
        "skip",
        &[
            ("bin.dat", b"foo\0foo"),
            ("big.txt", &big),
            ("ok.txt", b"foo"),
        ],
    );
    files.push("missing.txt".into());
    let hits = run(&dir, &files, "a", 100);
    assert!(hits.is_empty()); // "big.txt" is too big and "ok.txt" has no "a"
    assert_eq!(run(&dir, &files, "foo", 100).len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stops_at_the_limit_and_when_cancelled() {
    let (dir, files) = project("limit", &[("a.txt", "x\n".repeat(50).as_bytes())]);
    assert_eq!(run(&dir, &files, "x", 10).len(), 10);
    let cancel = AtomicBool::new(false);
    let mut n = 0;
    search(&dir, &files, "x", 100, &cancel, |_| {
        n += 1;
        cancel.store(true, Ordering::Relaxed);
    });
    assert_eq!(n, 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn empty_query_or_line_break_gives_nothing() {
    let (dir, files) = project("empty", &[("a.txt", b"a\nb")]);
    assert!(run(&dir, &files, "", 10).is_empty());
    assert!(run(&dir, &files, "a\nb", 10).is_empty());
    fs::remove_dir_all(dir).unwrap();
}
