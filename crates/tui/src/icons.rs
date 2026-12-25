//! Nerd Font icons for the sidebar and the top bar, and the command that the run button starts.

use std::path::Path;

pub(super) const PLAY: &str = "\u{f04b}";
pub(super) const SEARCH: &str = "\u{f002}";
pub(super) const COMMANDS: &str = "\u{f120}";
pub(super) const CLOSE: &str = "\u{f00d}";
pub(super) const SETTINGS: &str = "\u{f013}";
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

/// The names in the `"scripts"` object of a `package.json`.
fn npm_scripts(text: &str) -> Vec<String> {
    let Some(at) = text.find("\"scripts\"") else { return vec![] };
    let Some(open) = text[at..].find('{') else { return vec![] };
    let body = &text[at + open + 1..];
    let body = &body[..body.find('}').unwrap_or(body.len())];
    // The strings alternate: a name, a command, a name...
    body.split('"').skip(1).step_by(2).enumerate().filter(|(i, _)| i % 2 == 0).map(|(_, s)| s.to_string()).collect()
}

/// The targets of `Makefile`: the lines that start with a name and a colon.
fn make_targets(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with(['\t', ' ', '#', '.']))
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, rest)| !rest.starts_with('=') && !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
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
