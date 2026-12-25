use std::path::Path;
use zein_syntax::{Class, Lang, highlight, lang_for_path};

fn classes(lang: Lang, text: &str) -> Vec<Vec<(usize, usize, Class)>> {
    highlight(lang, text)
}

fn has(line: &[(usize, usize, Class)], from: usize, to: usize, class: Class) -> bool {
    line.iter()
        .any(|&(a, b, c)| a <= from && b >= to && c == class)
}

#[test]
fn finds_the_language_by_file_name() {
    assert_eq!(lang_for_path(Path::new("src/main.rs")), Some(Lang::Rust));
    assert_eq!(lang_for_path(Path::new("a.PY")), Some(Lang::Python));
    assert_eq!(lang_for_path(Path::new("Cargo.toml")), Some(Lang::Toml));
    assert_eq!(lang_for_path(Path::new("x.tsx")), Some(Lang::Tsx));
    assert_eq!(lang_for_path(Path::new("x.ts")), Some(Lang::TypeScript));
    assert_eq!(lang_for_path(Path::new("notes.txt")), None);
    assert_eq!(lang_for_path(Path::new("Makefile")), None);
}

#[test]
fn rust_keywords_strings_and_comments() {
    let l = classes(Lang::Rust, "fn main() {\n    let s = \"hi\"; // note\n}\n");
    assert!(has(&l[0], 0, 2, Class::Keyword), "{:?}", l[0]);
    assert!(has(&l[1], 4, 7, Class::Keyword), "{:?}", l[1]);
    assert!(has(&l[1], 12, 16, Class::String), "{:?}", l[1]);
    assert!(has(&l[1], 18, 25, Class::Comment), "{:?}", l[1]);
}

#[test]
fn there_is_one_entry_per_line() {
    assert_eq!(classes(Lang::Rust, "a\nb\nc").len(), 3);
    assert_eq!(classes(Lang::Rust, "a\nb\n").len(), 3); // the empty line after the last break
    assert_eq!(classes(Lang::Rust, "").len(), 1);
}

#[test]
fn columns_count_chars_not_bytes() {
    let l = classes(Lang::Python, "x = 'héé'  # ñ\n");
    assert!(has(&l[0], 4, 9, Class::String), "{:?}", l[0]);
    assert!(has(&l[0], 11, 14, Class::Comment), "{:?}", l[0]);
}

#[test]
fn a_span_that_crosses_lines_is_split_per_line() {
    let l = classes(Lang::Rust, "/* a\nb */ fn");
    assert!(has(&l[0], 0, 4, Class::Comment), "{:?}", l[0]);
    assert!(has(&l[1], 0, 4, Class::Comment), "{:?}", l[1]);
}

#[test]
fn other_languages_work() {
    let j = classes(Lang::Json, "{\"a\": 1}");
    assert!(
        has(&j[0], 1, 4, Class::Property) || has(&j[0], 1, 4, Class::String),
        "{:?}",
        j[0]
    );
    assert!(has(&j[0], 6, 7, Class::Number), "{:?}", j[0]);
    let t = classes(Lang::Toml, "[a]\nk = \"v\"\n");
    assert!(t[1].iter().any(|s| s.2 == Class::String), "{:?}", t[1]);
    let g = classes(Lang::Go, "package main\nfunc f() {}\n");
    assert!(has(&g[1], 0, 4, Class::Keyword), "{:?}", g[1]);
    let c = classes(Lang::C, "int x = 1; // c\n");
    assert!(has(&c[0], 0, 3, Class::Type), "{:?}", c[0]);
    let b = classes(Lang::Bash, "if true; then echo hi; fi\n");
    assert!(has(&b[0], 0, 2, Class::Keyword), "{:?}", b[0]);
    let js = classes(Lang::JavaScript, "const a = 'x';\n");
    assert!(has(&js[0], 0, 5, Class::Keyword), "{:?}", js[0]);
    let ts = classes(Lang::TypeScript, "const a: number = 1;\n");
    assert!(has(&ts[0], 0, 5, Class::Keyword), "{:?}", ts[0]);
    let md = classes(Lang::Markdown, "# Title\n\ntext\n");
    assert!(!md[0].is_empty(), "{:?}", md[0]);
}

#[test]
fn bad_input_does_not_panic() {
    classes(Lang::Rust, "fn ((( \"unterminated");
    classes(Lang::Json, "\u{0}\u{1}{{{");
}
