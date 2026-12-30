//! Nerd Font icons for the sidebar and the top bar, and the command that the run button starts.

use super::config::Color;
use std::path::Path;

pub(super) const FOLDER: &str = "\u{f07b}";
pub(super) const FOLDER_OPEN: &str = "\u{f07c}";

/// The icon of a file, by its name or its extension.
pub(super) fn file(name: &str) -> &'static str {
    match name {
        "Cargo.lock" | "package-lock.json" => return "\u{f023}",
        ".gitignore" | ".gitattributes" => return "\u{f1d3}",
        "Makefile" | "Dockerfile" => return "\u{f013}",
        _ => {}
    }
    match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("") {
        "rs" => "\u{e7a8}",
        "py" => "\u{e73c}",
        "js" | "mjs" | "cjs" => "\u{e74e}",
        "ts" | "tsx" => "\u{e628}",
        "md" => "\u{e73e}",
        "toml" | "yml" | "yaml" | "ini" => "\u{e615}",
        "json" => "\u{e60b}",
        "lua" => "\u{e620}",
        "html" => "\u{e736}",
        "css" => "\u{e749}",
        "sh" | "bash" | "zsh" => "\u{f489}",
        "c" | "h" => "\u{e61e}",
        "go" => "\u{e627}",
        _ => "\u{f15b}",
    }
}

pub(super) const FOLDER_COLOR: Color = Color::Indexed(4);

/// The colour of the icon of a file. It is an ANSI colour, so it follows the theme of the terminal.
/// Unknown files keep the colour of the terminal.
pub(super) fn file_color(name: &str) -> Color {
    let ansi = Color::Indexed;
    match name {
        "Cargo.lock" | "package-lock.json" => return ansi(8),
        ".gitignore" | ".gitattributes" => return ansi(1),
        "Makefile" | "Dockerfile" => return ansi(6),
        _ => {}
    }
    match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("") {
        "rs" => ansi(9),
        "py" => ansi(11),
        "js" | "mjs" | "cjs" | "json" => ansi(3),
        "ts" | "tsx" | "css" => ansi(12),
        "md" => ansi(6),
        "toml" | "yml" | "yaml" | "ini" => ansi(5),
        "lua" | "c" | "h" => ansi(4),
        "html" => ansi(1),
        "sh" | "bash" | "zsh" => ansi(2),
        "go" => ansi(14),
        _ => Color::Reset,
    }
}

/// Something that the run button can start.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RunTarget {
    pub(super) label: String,
    pub(super) program: String,
    pub(super) args: Vec<String>,
}

impl RunTarget {
    fn new(program: &str, args: &[&str]) -> Self {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        Self { label: std::iter::once(program).chain(args.iter().map(String::as_str)).collect::<Vec<_>>().join(" "), program: program.into(), args }
    }
}

/// The program that runs `file`, from its extension.
fn file_target(file: &Path, root: &Path) -> Option<RunTarget> {
    let name = file.display().to_string();
    let name = file.strip_prefix(root).map_or(name, |r| r.display().to_string());
    let program = match file.extension()?.to_str()? {
        "py" => "python3",
        "js" | "mjs" | "cjs" => "node",
        "lua" => "lua",
        "sh" => "sh",
        _ => return None,
    };
    Some(RunTarget::new(program, &[&name]))
}

/// The names in the `"scripts"` object of a `package.json`. A name that starts with `-` would look like an option.
fn npm_scripts(text: &str) -> Vec<String> {
    let Ok(serde_json::Value::Object(root)) = serde_json::from_str(text) else { return vec![] };
    let Some(serde_json::Value::Object(scripts)) = root.get("scripts") else { return vec![] };
    scripts.keys().filter(|name| !name.starts_with('-')).cloned().collect()
}

/// The targets of `Makefile`: the lines that start with a name and a colon.
fn make_targets(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with(['\t', ' ', '#', '.']))
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, rest)| !rest.starts_with('=') && !name.starts_with('-') && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// All that the run button can start in this project, the current file first.
pub(super) fn targets(file: Option<&Path>, root: &Path) -> Vec<RunTarget> {
    let mut out = vec![];
    out.extend(file.and_then(|f| file_target(f, root)));
    if root.join("Cargo.toml").is_file() {
        out.extend([RunTarget::new("cargo", &["run"]), RunTarget::new("cargo", &["run", "--release"]), RunTarget::new("cargo", &["test"]), RunTarget::new("cargo", &["build"])]);
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        out.extend(npm_scripts(&text).iter().map(|s| RunTarget::new("npm", &["run", s])));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("Makefile")) {
        out.extend(make_targets(&text).iter().map(|s| RunTarget::new("make", &[s])));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_follow_the_name_and_the_extension() {
        assert_eq!(file("main.rs"), "\u{e7a8}");
        assert_eq!(file("Cargo.lock"), "\u{f023}");
        assert_eq!(file("notes"), "\u{f15b}");
    }

    #[test]
    fn icons_have_a_colour_for_the_language() {
        assert_ne!(file_color("main.rs"), file_color("main.py"));
        assert_eq!(file_color("a.toml"), file_color("b.yml"));
        assert_eq!(file_color("notes"), Color::Reset);
    }

    #[test]
    fn script_and_target_names_are_read_safely() {
        // A brace inside a string must not end the "scripts" object, and a name must not look like an option.
        let json = r#"{"name": "x", "scripts": {"a": "echo }", "-bad": "y", "b": "z"}, "other": {"c": "d"}}"#;
        assert_eq!(npm_scripts(json), ["a", "b"]);
        assert!(npm_scripts("not json").is_empty());
        assert!(npm_scripts(r#"{"scripts": ["x"]}"#).is_empty());
        assert_eq!(make_targets("-j: x\nall: y\n--version:\ngood-one:\n"), ["all", "good-one"]);
    }

    #[test]
    fn the_targets_come_from_the_project_files() {
        let dir = std::env::temp_dir().join(format!("zein-targets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        std::fs::write(dir.join("package.json"), r#"{"scripts": {"dev": "vite", "build": "vite build"}}"#).unwrap();
        std::fs::write(dir.join("Makefile"), "all: x\n\tcc\n.PHONY: all\ntest:\n\techo\n").unwrap();
        let labels: Vec<String> = targets(Some(Path::new("a.py")), &dir).into_iter().map(|t| t.label).collect();
        for want in ["python3 a.py", "cargo run", "cargo test", "npm run dev", "npm run build", "make all", "make test"] {
            assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
