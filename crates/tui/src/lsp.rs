//! Which language server to use for a file, and the state of each server that we started.

use std::{collections::HashMap, path::Path};
use zein_lsp::Client;
use zein_syntax::Lang;

/// The command line of the server for a language: the config file first, then the default.
pub fn command_for(lang: Lang, config: &HashMap<String, Vec<String>>) -> Option<Vec<String>> {
    if let Some(c) = config.get(lang.name()).filter(|c| !c.is_empty()) {
        return Some(c.clone());
    }
    let cmd: &[&str] = match lang {
        Lang::Rust => &["rust-analyzer"],
        Lang::Python => &["pyright-langserver", "--stdio"],
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => &["typescript-language-server", "--stdio"],
        Lang::Go => &["gopls"],
        Lang::C => &["clangd"],
        _ => return None,
    };
    Some(cmd.iter().map(|s| s.to_string()).collect())
}

/// The `languageId` that servers expect.
pub fn language_id(lang: Lang) -> &'static str {
    match lang {
        Lang::Tsx => "typescriptreact",
        Lang::Bash => "shellscript",
        other => other.name(),
    }
}

/// True if the program is a file, or is in a folder of `PATH`.
pub fn exists(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

pub enum State {
    /// The program is not installed.
    Missing(String),
    Running(Client),
    /// The program started and stopped again.
    Stopped(String),
}

impl State {
    pub fn label(&self) -> String {
        match self {
            State::Missing(p) => format!("LSP: {p} not found"),
            State::Running(c) if c.is_ready() => "LSP: on".into(),
            State::Running(_) => "LSP: starting".into(),
            State::Stopped(p) => format!("LSP: {p} stopped"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_servers_and_config_override() {
        let none = HashMap::new();
        assert_eq!(command_for(Lang::Go, &none), Some(vec!["gopls".to_string()]));
        assert_eq!(command_for(Lang::Python, &none).unwrap()[1], "--stdio");
        assert_eq!(command_for(Lang::Json, &none), None);
        let cfg = HashMap::from([("go".to_string(), vec!["mygopls".to_string(), "-x".to_string()])]);
        assert_eq!(command_for(Lang::Go, &cfg).unwrap(), ["mygopls", "-x"]);
        assert_eq!(command_for(Lang::TypeScript, &cfg), command_for(Lang::Tsx, &cfg));
    }

    #[test]
    fn language_ids() {
        assert_eq!(language_id(Lang::Rust), "rust");
        assert_eq!(language_id(Lang::Tsx), "typescriptreact");
    }

    #[test]
    fn finds_programs() {
        assert!(exists("sh"));
        assert!(!exists("no-such-program-zein"));
        assert!(exists("/bin/sh"));
    }
}
