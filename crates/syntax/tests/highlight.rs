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

fn word(lang: Lang, text: &str, line: usize, word: &str) -> Option<Class> {
    let l = classes(lang, text);
    let col = text.lines().nth(line)?.find(word)?;
    l[line]
        .iter()
        .rev()
        .find(|&&(a, b, _)| a <= col && b >= col + word.len())
        .map(|s| s.2)
}

#[test]
fn rust_methods_and_libraries_have_their_own_class() {
    let code = "use std::collections::HashMap;\nfn main() {\n    let s = std::fs::read_to_string(p);\n    obj.method(x);\n}\nimpl Foo { fn bar(&self) {} }\n";
    assert_eq!(word(Lang::Rust, code, 0, "std"), Some(Class::Module));
    assert_eq!(
        word(Lang::Rust, code, 0, "collections"),
        Some(Class::Module)
    );
    assert_eq!(word(Lang::Rust, code, 2, "std"), Some(Class::Module));
    assert_eq!(word(Lang::Rust, code, 2, "fs"), Some(Class::Module));
    assert_eq!(
        word(Lang::Rust, code, 2, "read_to_string"),
        Some(Class::Function)
    );
    assert_eq!(word(Lang::Rust, code, 3, "method"), Some(Class::Method));
    assert_eq!(word(Lang::Rust, code, 5, "bar"), Some(Class::Method));
    assert_eq!(word(Lang::Rust, code, 1, "main"), Some(Class::Function));
}

#[test]
fn python_methods_and_imports() {
    let code = "import os\nclass A:\n    def m(self):\n        os.path.join(a)\n        self.foo()\ndef top():\n    pass\n";
    assert_eq!(word(Lang::Python, code, 0, "os"), Some(Class::Module));
    assert_eq!(word(Lang::Python, code, 2, "m"), Some(Class::Method));
    assert_eq!(word(Lang::Python, code, 3, "join"), Some(Class::Method));
    assert_eq!(word(Lang::Python, code, 4, "foo"), Some(Class::Method));
    assert_eq!(word(Lang::Python, code, 5, "top"), Some(Class::Function));
}

#[test]
fn go_methods_and_packages() {
    let code = "package main\nfunc (s *S) M() {\n    fmt.Println(1)\n    s.run()\n}\n";
    assert_eq!(word(Lang::Go, code, 0, "main"), Some(Class::Module));
    assert_eq!(word(Lang::Go, code, 1, "M"), Some(Class::Method));
    assert_eq!(word(Lang::Go, code, 2, "Println"), Some(Class::Method));
    assert_eq!(word(Lang::Go, code, 3, "run"), Some(Class::Method));
}

#[test]
fn javascript_methods() {
    let code = "class A { m() { this.run(); } }\n";
    assert_eq!(word(Lang::JavaScript, code, 0, "run"), Some(Class::Method));
}

#[test]
fn astro_and_css_files_have_a_language() {
    assert_eq!(
        lang_for_path(Path::new("src/pages/index.astro")),
        Some(Lang::Astro)
    );
    assert_eq!(lang_for_path(Path::new("a.css")), Some(Lang::Css));
    assert_eq!(Lang::Astro.name(), "astro");
}

#[test]
fn astro_colours_the_markup_and_the_code_inside_it() {
    let text = "---\nconst title: string = \"Hi\";\n---\n<h1 class=\"big\">{title}</h1>\n<style>\n  h1 { color: red; }\n</style>\n";
    let l = classes(Lang::Astro, text);
    assert!(
        has(&l[1], 0, 5, Class::Keyword),
        "frontmatter is TypeScript: {:?}",
        l[1]
    );
    assert!(has(&l[1], 22, 26, Class::String), "{:?}", l[1]);
    assert!(has(&l[3], 1, 3, Class::Tag), "{:?}", l[3]);
    assert!(has(&l[3], 4, 9, Class::Property), "{:?}", l[3]);
    assert!(
        l[5].iter()
            .any(|&(_, _, c)| c == Class::Property || c == Class::Constant || c == Class::Keyword),
        "style is CSS: {:?}",
        l[5]
    );
}

#[test]
fn css_colours_selectors_properties_and_values() {
    let l = classes(Lang::Css, "a { color: #fff; margin: 4px; } /* note */\n");
    assert!(!l[0].is_empty());
    assert!(
        l[0].iter().any(|&(_, _, c)| c == Class::Comment),
        "{:?}",
        l[0]
    );
    assert!(
        l[0].iter().any(|&(_, _, c)| c == Class::Number),
        "{:?}",
        l[0]
    );
}

#[test]
fn more_languages_have_colours() {
    let cases = [
        ("index.html", Lang::Html, "<p class=\"a\">hi</p>\n"),
        ("App.vue", Lang::Html, "<template><p>hi</p></template>\n"),
        ("App.svelte", Lang::Html, "<p>hi</p>\n"),
        ("ci.yml", Lang::Yaml, "name: build # note\non: push\n"),
        ("a.yaml", Lang::Yaml, "k: v\n"),
        ("a.cpp", Lang::Cpp, "int main() { return 0; } // x\n"),
        ("b.hpp", Lang::Cpp, "class A {};\n"),
        ("A.java", Lang::Java, "class A { int x = 1; } // x\n"),
        ("a.rb", Lang::Ruby, "def hi\n  puts \"x\" # c\nend\n"),
        ("a.lua", Lang::Lua, "local x = 1 -- c\nfunction f() end\n"),
    ];
    for (file, lang, text) in cases {
        assert_eq!(lang_for_path(Path::new(file)), Some(lang), "{file}");
        let l = classes(lang, text);
        assert!(
            l.iter().any(|line| !line.is_empty()),
            "{file} has no colours"
        );
    }
}

#[test]
fn script_and_style_inside_html_are_coloured_as_code() {
    let l = classes(Lang::Html, "<script>\n  const x = 1;\n</script>\n");
    assert!(has(&l[1], 2, 7, Class::Keyword), "{:?}", l[1]);
}

#[test]
fn files_without_an_extension_are_found_by_name() {
    assert_eq!(lang_for_path(Path::new("Rakefile")), Some(Lang::Ruby));
    assert_eq!(lang_for_path(Path::new("Gemfile")), Some(Lang::Ruby));
    assert_eq!(lang_for_path(Path::new(".bashrc")), Some(Lang::Bash));
    assert_eq!(lang_for_path(Path::new("Makefile")), None);
}

#[test]
fn every_language_with_comments_names_its_comment_marks() {
    assert_eq!(Lang::Rust.comment(), Some(("//", "")));
    assert_eq!(Lang::Python.comment(), Some(("#", "")));
    assert_eq!(Lang::Lua.comment(), Some(("--", "")));
    assert_eq!(Lang::Css.comment(), Some(("/*", "*/")));
    assert_eq!(Lang::Html.comment(), Some(("<!--", "-->")));
    assert_eq!(Lang::Astro.comment(), Some(("<!--", "-->")));
    assert_eq!(Lang::Json.comment(), None);
    for lang in [
        Lang::JavaScript,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::Go,
        Lang::C,
        Lang::Cpp,
        Lang::Java,
    ] {
        assert_eq!(lang.comment(), Some(("//", "")), "{lang:?}");
    }
    for lang in [Lang::Bash, Lang::Toml, Lang::Yaml, Lang::Ruby] {
        assert_eq!(lang.comment(), Some(("#", "")), "{lang:?}");
    }
}
