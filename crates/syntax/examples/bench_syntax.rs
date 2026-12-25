//! Speed check. Run: `cargo run --release -p zein-syntax --example bench_syntax`

use std::time::Instant;
use zein_syntax::{Lang, highlight};

fn main() {
    let src = include_str!("../src/lib.rs");
    for (name, lang, size) in [("rust", Lang::Rust, 10_000), ("rust", Lang::Rust, 100)] {
        let text = src.repeat(size * 1000 / src.len() + 1);
        highlight(lang, "fn a() {}"); // build the queries first
        let t = Instant::now();
        let lines = highlight(lang, &text);
        println!(
            "{name} {:>5} KB, {:>6} lines: {:.1?}",
            text.len() / 1000,
            lines.len(),
            t.elapsed()
        );
    }
    let t = Instant::now();
    highlight(Lang::Python, "x = 1");
    println!(
        "first python highlight, with the query build: {:.1?}",
        t.elapsed()
    );
}
