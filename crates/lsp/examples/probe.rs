//! Try a language server. Run in a project folder:
//! `cargo run -p zein-lsp --example probe -- <file> <line> <col> <server> [args...]`
//! The line and the column start at 1. Set `PROBE_LANG` to the `languageId` (for example `typescript`). It prints what the server says about the file.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use zein_lsp::{Client, Event};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 4 {
        eprintln!("usage: probe <file> <line> <col> <server> [args...]");
        return;
    }
    let root = std::env::current_dir().unwrap();
    let file = std::fs::canonicalize(PathBuf::from(&a[0])).unwrap();
    let (line, col): (usize, usize) = (
        a[1].parse::<usize>().unwrap() - 1,
        a[2].parse::<usize>().unwrap() - 1,
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let mut c = Client::start(&a[3..], &root).expect("cannot start the server");
    let lang = std::env::var("PROBE_LANG").unwrap_or_else(|_| "x".into());
    c.open(&file, &lang, 1, &text);
    let (mut asked, deadline) = (false, Instant::now() + Duration::from_secs(60));
    let mut want = 0;
    while Instant::now() < deadline {
        for e in c.poll() {
            match e {
                Event::Ready => println!("ready"),
                Event::Diagnostics { path, items } => {
                    println!("diagnostics for {}: {}", path.display(), items.len());
                    for d in items.iter().take(3) {
                        println!(
                            "  {}:{} {:?} {}",
                            d.line + 1,
                            d.col + 1,
                            d.severity,
                            d.message.lines().next().unwrap_or("")
                        );
                    }
                    if !asked && c.is_ready() {
                        asked = true;
                        // PROBE_CHANGE=<file>: send that file as a new version of the text first.
                        if let Ok(f) = std::env::var("PROBE_CHANGE") {
                            c.change(&file, 5, &std::fs::read_to_string(f).unwrap());
                        }
                        c.hover(&file, line, col);
                        c.definition(&file, line, col);
                        c.completion(&file, line, col);
                        want = 3;
                    }
                }
                Event::Hover { text, .. } => {
                    println!(
                        "hover: {:?}",
                        text.map(|t| t.lines().take(2).collect::<Vec<_>>().join(" | "))
                    );
                    want -= 1;
                }
                Event::Definition { locations, .. } => {
                    println!(
                        "definition: {:?}",
                        locations
                            .iter()
                            .map(|l| (
                                l.path.file_name().unwrap().to_owned(),
                                l.line + 1,
                                l.col + 1
                            ))
                            .collect::<Vec<_>>()
                    );
                    want -= 1;
                }
                Event::Completion { items, .. } => {
                    println!(
                        "completion: {} items, first: {:?}",
                        items.len(),
                        items.first().map(|i| &i.label)
                    );
                    want -= 1;
                }
                Event::Format { .. }
                | Event::References { .. }
                | Event::Rename { .. }
                | Event::Actions { .. }
                | Event::Symbols { .. }
                | Event::Failed { .. } => {}
                Event::Exited => return println!("server exited"),
            }
        }
        if asked && want == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("timeout");
}
