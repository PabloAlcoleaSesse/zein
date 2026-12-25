//! Speed check. Run: `cargo run --release -p zein-core --example bench`
//! Each line shows the time of one operation. Compare the numbers before and after a change.

use std::time::Instant;
use zein_core::Buffer;

fn time<T>(name: &str, runs: u32, mut f: impl FnMut() -> T) {
    let start = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(f());
    }
    println!("{name:<40} {:>10.2?}", start.elapsed() / runs);
}

fn main() {
    // 100 MB file of short lines, and one 1 MB line (a minified file).
    let lines = "let value = compute(a, b, c); // some code\n".repeat(2_400_000);
    let long = "x".repeat(1_000_000);
    let dir = std::env::temp_dir().join(format!("zein-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (big, one) = (dir.join("big.txt"), dir.join("one.txt"));
    std::fs::write(&big, &lines).unwrap();
    std::fs::write(&one, &long).unwrap();

    time("open 100 MB file", 3, || Buffer::open(&big).unwrap());

    let mut b = Buffer::open(&big).unwrap();
    b.set_cursor_at(1_000_000, 10, false);
    time("type one char in the middle", 1000, || b.insert_str("a"));
    time("backspace in the middle", 1000, || b.backspace());
    time("undo + redo", 1000, || {
        b.undo();
        b.redo();
    });
    time("move down one line", 1000, || b.down(false));
    time("render 60 visible lines (line_text)", 1000, || {
        (1_000_000..1_000_060)
            .map(|l| b.line_text(l).len())
            .sum::<usize>()
    });

    time("find, no match, 100 MB (worst case)", 1, || {
        b.find("zzz_not_here", 0, true)
    });
    let re = zein_core::regex("zzz_not_[a-z]+").unwrap();
    time("regex find, no match, 100 MB", 1, || {
        b.find_regex(&re, 0, true)
    });
    time("find, next match on the same line", 1000, || {
        b.find("compute", 1_000_000, true)
    });
    time("fuzzy score of one path", 10000, || {
        zein_core::fuzzy::score("src/mn", "crates/tui/src/main.rs")
    });

    let mut l = Buffer::open(&one).unwrap();
    l.set_cursor_at(0, 500_000, false);
    time("1 MB line: type one char", 1000, || l.insert_str("a"));
    time("1 MB line: render one line_text", 100, || {
        l.line_text(0).len()
    });
    time("1 MB line: move left", 1000, || l.left(false));
    time("1 MB line: End key", 100, || l.end());

    std::fs::remove_dir_all(&dir).unwrap();
}
