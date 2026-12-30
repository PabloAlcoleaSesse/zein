//! Syntax highlighting with tree-sitter. It returns colour classes per line.

use std::{cell::RefCell, collections::HashMap, path::Path};
use tree_sitter::Language;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Json,
    Toml,
    Bash,
    Go,
    C,
    Markdown,
    Css,
    /// Also used for Vue and Svelte files.
    Html,
    Yaml,
    Cpp,
    Java,
    Ruby,
    Lua,
    /// HTML with a TypeScript block, `{expressions}`, `<script>` and `<style>`.
    Astro,
}

impl Lang {
    /// The name that a language server and the config file use.
    /// How a comment starts, and how it ends (empty for a comment that ends with the line).
    /// JSON has no comments.
    pub fn comment(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Lang::Rust
            | Lang::JavaScript
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Go
            | Lang::C
            | Lang::Cpp
            | Lang::Java => ("//", ""),
            Lang::Python | Lang::Bash | Lang::Toml | Lang::Yaml | Lang::Ruby => ("#", ""),
            Lang::Lua => ("--", ""),
            Lang::Css => ("/*", "*/"),
            Lang::Html | Lang::Astro | Lang::Markdown => ("<!--", "-->"),
            Lang::Json => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript | Lang::Tsx => "typescript",
            Lang::Json => "json",
            Lang::Toml => "toml",
            Lang::Bash => "bash",
            Lang::Go => "go",
            Lang::C => "c",
            Lang::Markdown => "markdown",
            Lang::Css => "css",
            Lang::Html => "html",
            Lang::Yaml => "yaml",
            Lang::Cpp => "cpp",
            Lang::Java => "java",
            Lang::Ruby => "ruby",
            Lang::Lua => "lua",
            Lang::Astro => "astro",
        }
    }
}

pub fn lang_for_path(path: &Path) -> Option<Lang> {
    // Some files have no extension.
    match path.file_name()?.to_str()? {
        "Rakefile" | "Gemfile" | "Podfile" | "Vagrantfile" => return Some(Lang::Ruby),
        ".bashrc" | ".bash_profile" | ".zshrc" | ".zprofile" | ".profile" => {
            return Some(Lang::Bash);
        }
        _ => {}
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => Lang::Rust,
        "py" | "pyi" => Lang::Python,
        "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
        "ts" | "mts" | "cts" => Lang::TypeScript,
        "tsx" => Lang::Tsx,
        "json" | "jsonc" => Lang::Json,
        "toml" => Lang::Toml,
        "sh" | "bash" | "zsh" => Lang::Bash,
        "go" => Lang::Go,
        "c" | "h" => Lang::C,
        "md" | "markdown" => Lang::Markdown,
        "css" => Lang::Css,
        "html" | "htm" | "vue" | "svelte" => Lang::Html,
        "yml" | "yaml" => Lang::Yaml,
        "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => Lang::Cpp,
        "java" => Lang::Java,
        "rb" | "rake" | "gemspec" => Lang::Ruby,
        "lua" => Lang::Lua,
        "astro" => Lang::Astro,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    Keyword,
    String,
    Escape,
    Comment,
    Function,
    /// A method: a call on a value, or a function inside a class or an `impl`.
    Method,
    Type,
    /// A library, a package or a namespace.
    Module,
    Number,
    Constant,
    Operator,
    Punctuation,
    Variable,
    Property,
    Attribute,
    Tag,
    Heading,
    Link,
}

/// The capture names that we ask tree-sitter for, and the class of each.
const NAMES: &[(&str, Class)] = &[
    ("attribute", Class::Attribute),
    ("comment", Class::Comment),
    ("constant.builtin", Class::Constant),
    ("constant", Class::Constant),
    ("boolean", Class::Constant),
    ("constructor", Class::Type),
    ("escape", Class::Escape),
    ("string.escape", Class::Escape),
    ("function.builtin", Class::Function),
    ("function.macro", Class::Function),
    ("function.method", Class::Method),
    ("method", Class::Method),
    ("function", Class::Function),
    ("keyword", Class::Keyword),
    ("label", Class::Attribute),
    ("markup.heading", Class::Heading),
    ("text.title", Class::Heading),
    ("markup.link", Class::Link),
    ("text.uri", Class::Link),
    ("text.reference", Class::Link),
    ("markup.raw", Class::String),
    ("text.literal", Class::String),
    ("module", Class::Module),
    ("namespace", Class::Module),
    ("number", Class::Number),
    ("operator", Class::Operator),
    ("property", Class::Property),
    ("punctuation.bracket", Class::Punctuation),
    ("punctuation.delimiter", Class::Punctuation),
    ("punctuation.special", Class::Operator),
    ("punctuation", Class::Punctuation),
    ("string.special", Class::String),
    ("string", Class::String),
    ("tag", Class::Tag),
    ("type.builtin", Class::Type),
    ("type", Class::Type),
    ("variable.builtin", Class::Keyword),
    ("variable.parameter", Class::Variable),
    ("variable", Class::Variable),
];

/// Patterns that we add after the query of the grammar. The grammars leave out the methods
/// and the library names, or they colour them as properties. A later pattern wins.
fn extra(lang: Lang) -> &'static str {
    match lang {
        Lang::Rust => {
            r#"
((scoped_identifier path: (identifier) @module) (#match? @module "^[a-z_]"))
((scoped_identifier path: (scoped_identifier name: (identifier) @module)) (#match? @module "^[a-z_]"))
((scoped_use_list path: (identifier) @module) (#match? @module "^[a-z_]"))
((scoped_use_list path: (scoped_identifier name: (identifier) @module)) (#match? @module "^[a-z_]"))
(call_expression function: (field_expression field: (field_identifier) @method))
(impl_item body: (declaration_list (function_item name: (identifier) @method)))
"#
        }
        Lang::Python => {
            r#"
(import_statement name: (dotted_name (identifier) @module))
(import_statement name: (aliased_import name: (dotted_name (identifier) @module)))
(import_from_statement module_name: (dotted_name (identifier) @module))
(call function: (attribute attribute: (identifier) @method))
(class_definition body: (block (function_definition name: (identifier) @method)))
"#
        }
        Lang::Go => {
            r#"
(package_clause (package_identifier) @module)
(call_expression function: (selector_expression field: (field_identifier) @method))
(method_declaration name: (field_identifier) @method)
"#
        }
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => {
            r#"
(call_expression function: (member_expression property: (property_identifier) @method))
(method_definition name: (property_identifier) @method)
"#
        }
        _ => "",
    }
}

/// The code inside an Astro file: the TypeScript block, the expressions, `<script>` and `<style>`.
const ASTRO_INJECTIONS: &str = include_str!("astro_injections.scm");

/// The language that an injection names.
fn injected(name: &str) -> Option<Lang> {
    match name {
        "typescript" => Some(Lang::TypeScript),
        "javascript" => Some(Lang::JavaScript),
        "css" => Some(Lang::Css),
        _ => None,
    }
}

fn build(lang: Lang) -> Option<HighlightConfiguration> {
    let (language, query): (Language, String) = match lang {
        Lang::Rust => (
            tree_sitter_rust::LANGUAGE.into(),
            tree_sitter_rust::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Python => (
            tree_sitter_python::LANGUAGE.into(),
            tree_sitter_python::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::JavaScript => (
            tree_sitter_javascript::LANGUAGE.into(),
            tree_sitter_javascript::HIGHLIGHT_QUERY.into(),
        ),
        Lang::TypeScript => (
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            ),
        ),
        Lang::Tsx => (
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            ),
        ),
        Lang::Json => (
            tree_sitter_json::LANGUAGE.into(),
            tree_sitter_json::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Toml => (
            tree_sitter_toml_ng::LANGUAGE.into(),
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Bash => (
            tree_sitter_bash::LANGUAGE.into(),
            tree_sitter_bash::HIGHLIGHT_QUERY.into(),
        ),
        Lang::Go => (
            tree_sitter_go::LANGUAGE.into(),
            tree_sitter_go::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::C => (
            tree_sitter_c::LANGUAGE.into(),
            tree_sitter_c::HIGHLIGHT_QUERY.into(),
        ),
        Lang::Markdown => (
            tree_sitter_md::LANGUAGE.into(),
            tree_sitter_md::HIGHLIGHT_QUERY_BLOCK.into(),
        ),
        Lang::Css => (
            tree_sitter_css::LANGUAGE.into(),
            tree_sitter_css::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Html => (
            tree_sitter_html::LANGUAGE.into(),
            tree_sitter_html::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Yaml => (
            tree_sitter_yaml::LANGUAGE.into(),
            tree_sitter_yaml::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Cpp => (
            tree_sitter_cpp::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY
            ),
        ),
        Lang::Java => (
            tree_sitter_java::LANGUAGE.into(),
            tree_sitter_java::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Ruby => (
            tree_sitter_ruby::LANGUAGE.into(),
            tree_sitter_ruby::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Lua => (
            tree_sitter_lua::LANGUAGE.into(),
            tree_sitter_lua::HIGHLIGHTS_QUERY.into(),
        ),
        Lang::Astro => (
            tree_sitter_astro_next::LANGUAGE.into(),
            include_str!("astro_highlights.scm").into(),
        ),
    };
    let query = format!("{query}\n{}", extra(lang));
    let injections = match lang {
        Lang::Astro => ASTRO_INJECTIONS,
        Lang::Html => tree_sitter_html::INJECTIONS_QUERY,
        _ => "",
    };
    let mut config =
        HighlightConfiguration::new(language, lang.name(), &query, injections, "").ok()?;
    config.configure(&NAMES.iter().map(|n| n.0).collect::<Vec<_>>());
    Some(config)
}

thread_local! {
    // Building a configuration compiles the queries. Each thread builds one per language, once.
    static CACHE: RefCell<(Highlighter, HashMap<Lang, Option<HighlightConfiguration>>)> =
        RefCell::new((Highlighter::new(), HashMap::new()));
}

/// Colour spans for each line of `text`: `(first column, end column, class)`. Columns count chars.
/// The result has one entry per line, as many as `text.split('\n')` gives.
pub fn highlight(lang: Lang, text: &str) -> Vec<Vec<(usize, usize, Class)>> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let mut out = vec![Vec::new(); starts.len()];
    CACHE.with_borrow_mut(|(hl, configs)| {
        let needed: &[Lang] = if matches!(lang, Lang::Astro | Lang::Html) {
            &[lang, Lang::TypeScript, Lang::JavaScript, Lang::Css]
        } else {
            &[lang]
        };
        for &l in needed {
            configs.entry(l).or_insert_with(|| build(l));
        }
        let Some(Some(config)) = configs.get(&lang) else {
            return;
        };
        let configs = &*configs;
        let inject = |name: &str| {
            injected(name)
                .and_then(|l| configs.get(&l))
                .and_then(Option::as_ref)
        };
        let Ok(events) = hl.highlight(config, text.as_bytes(), None, None, inject) else {
            return;
        };
        let ascii = text.is_ascii();
        let col = |line: usize, byte: usize| {
            if ascii {
                byte - starts[line]
            } else {
                text.get(starts[line]..byte)
                    .map_or(byte - starts[line], |s| s.chars().count())
            }
        };
        let (mut stack, mut line) = (Vec::new(), 0);
        for event in events {
            match event {
                Ok(HighlightEvent::HighlightStart(h)) => stack.push(NAMES[h.0].1),
                Ok(HighlightEvent::HighlightEnd) => {
                    stack.pop();
                }
                Ok(HighlightEvent::Source { start, end }) => {
                    let Some(&class) = stack.last() else { continue };
                    let mut from = start;
                    while line + 1 < starts.len() && starts[line + 1] <= from {
                        line += 1;
                    }
                    while from < end {
                        let line_end = starts.get(line + 1).map_or(text.len(), |s| s - 1);
                        let to = end.min(line_end);
                        if from < to {
                            out[line].push((col(line, from), col(line, to), class));
                        }
                        if end <= line_end || line + 1 >= starts.len() {
                            break;
                        }
                        line += 1;
                        from = starts[line];
                    }
                }
                Err(_) => break,
            }
        }
    });
    out
}
