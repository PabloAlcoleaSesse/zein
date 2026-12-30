//! Which language server to use for a file, and the state of each server that we started.

use serde_json::{Value, json};
use std::{collections::HashMap, path::{Path, PathBuf}};
use zein_lsp::Client;

/// What the user wrote under `[lsp.NAME]` in the config file.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct User {
    pub command: Option<String>,
    pub args: Vec<String>,
    /// File extensions or file names that belong to this server. They add a language that Zein does not know.
    pub extensions: Vec<String>,
    /// The `languageId` for those files. The default is the name of the section.
    pub id: Option<String>,
}

/// A language server that Zein knows. `files` are extensions or file names, each with its `languageId`.
struct Builtin {
    key: &'static str,
    cmd: &'static [&'static str],
    files: &'static [(&'static str, &'static str)],
}

/// One row for each server. To support a language, add a row here.
const BUILTIN: &[Builtin] = &[
    Builtin { key: "rust", cmd: &["rust-analyzer"], files: &[("rs", "rust")] },
    Builtin { key: "python", cmd: &["pyright-langserver", "--stdio"], files: &[("py", "python"), ("pyi", "python")] },
    Builtin { key: "typescript", cmd: &["typescript-language-server", "--stdio"], files: &[
        ("js", "javascript"), ("mjs", "javascript"), ("cjs", "javascript"), ("jsx", "javascriptreact"),
        ("ts", "typescript"), ("mts", "typescript"), ("cts", "typescript"), ("tsx", "typescriptreact")] },
    Builtin { key: "go", cmd: &["gopls"], files: &[("go", "go")] },
    Builtin { key: "c", cmd: &["clangd"], files: &[("c", "c"), ("h", "c")] },
    Builtin { key: "cpp", cmd: &["clangd"], files: &[("cc", "cpp"), ("cpp", "cpp"), ("cxx", "cpp"), ("hh", "cpp"), ("hpp", "cpp"), ("hxx", "cpp")] },
    Builtin { key: "astro", cmd: &["astro-ls", "--stdio"], files: &[("astro", "astro")] },
    Builtin { key: "vue", cmd: &["vue-language-server", "--stdio"], files: &[("vue", "vue")] },
    Builtin { key: "svelte", cmd: &["svelteserver", "--stdio"], files: &[("svelte", "svelte")] },
    Builtin { key: "html", cmd: &["vscode-html-language-server", "--stdio"], files: &[("html", "html"), ("htm", "html")] },
    Builtin { key: "css", cmd: &["vscode-css-language-server", "--stdio"], files: &[("css", "css"), ("scss", "scss"), ("less", "less")] },
    Builtin { key: "json", cmd: &["vscode-json-language-server", "--stdio"], files: &[("json", "json"), ("jsonc", "jsonc")] },
    Builtin { key: "yaml", cmd: &["yaml-language-server", "--stdio"], files: &[("yml", "yaml"), ("yaml", "yaml")] },
    Builtin { key: "bash", cmd: &["bash-language-server", "start"], files: &[
        ("sh", "shellscript"), ("bash", "shellscript"), ("zsh", "shellscript"), (".bashrc", "shellscript"), (".zshrc", "shellscript")] },
    Builtin { key: "java", cmd: &["jdtls"], files: &[("java", "java")] },
    Builtin { key: "kotlin", cmd: &["kotlin-language-server"], files: &[("kt", "kotlin"), ("kts", "kotlin")] },
    Builtin { key: "php", cmd: &["intelephense", "--stdio"], files: &[("php", "php")] },
    Builtin { key: "ruby", cmd: &["ruby-lsp"], files: &[("rb", "ruby"), ("rake", "ruby"), ("gemspec", "ruby"), ("Rakefile", "ruby"), ("Gemfile", "ruby")] },
    Builtin { key: "lua", cmd: &["lua-language-server"], files: &[("lua", "lua")] },
    Builtin { key: "zig", cmd: &["zls"], files: &[("zig", "zig")] },
    Builtin { key: "csharp", cmd: &["csharp-ls"], files: &[("cs", "csharp")] },
    Builtin { key: "swift", cmd: &["sourcekit-lsp"], files: &[("swift", "swift")] },
    Builtin { key: "elixir", cmd: &["elixir-ls"], files: &[("ex", "elixir"), ("exs", "elixir")] },
    Builtin { key: "haskell", cmd: &["haskell-language-server-wrapper", "--lsp"], files: &[("hs", "haskell")] },
    Builtin { key: "ocaml", cmd: &["ocamllsp"], files: &[("ml", "ocaml"), ("mli", "ocaml")] },
    Builtin { key: "dart", cmd: &["dart", "language-server"], files: &[("dart", "dart")] },
    Builtin { key: "terraform", cmd: &["terraform-ls", "serve"], files: &[("tf", "terraform")] },
    Builtin { key: "nix", cmd: &["nil"], files: &[("nix", "nix")] },
    Builtin { key: "dockerfile", cmd: &["docker-langserver", "--stdio"], files: &[("Dockerfile", "dockerfile")] },
];

/// The server of a file.
#[derive(Debug, PartialEq)]
pub struct Spec {
    /// The name of the server. It is the section `[lsp.NAME]` of the config file. One process runs for each name.
    pub key: String,
    /// The `languageId` of the file.
    pub id: String,
    pub cmd: Vec<String>,
}

fn matches(pattern: &str, name: &str, ext: &str) -> bool {
    let p = pattern.trim_start_matches('.');
    !p.is_empty() && (pattern == name || p.eq_ignore_ascii_case(ext))
}

/// The server for a file: a language that the user added, or a known one. The command of the user wins.
pub fn spec_for(path: &Path, user: &HashMap<String, User>) -> Option<Spec> {
    let name = path.file_name()?.to_str()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut added: Vec<_> = user.iter().filter(|(_, u)| u.extensions.iter().any(|p| matches(p, name, ext))).collect();
    added.sort_by_key(|(key, _)| key.as_str());
    if let Some((key, u)) = added.first() {
        let cmd: Vec<String> = u.command.iter().cloned().chain(u.args.iter().cloned()).collect();
        return (!cmd.is_empty()).then(|| Spec { key: key.to_string(), id: u.id.clone().unwrap_or_else(|| key.to_string()), cmd });
    }
    let (b, id) = BUILTIN.iter().find_map(|b| b.files.iter().find(|(p, _)| matches(p, name, ext)).map(|(_, id)| (b, *id)))?;
    let over = user.get(b.key);
    let program = over.and_then(|u| u.command.as_deref()).unwrap_or(b.cmd[0]);
    let args: Vec<String> = match over {
        Some(u) if u.command.is_some() || !u.args.is_empty() => u.args.clone(),
        _ => b.cmd[1..].iter().map(|s| s.to_string()).collect(),
    };
    Some(Spec { key: b.key.to_string(), id: over.and_then(|u| u.id.clone()).unwrap_or_else(|| id.to_string()), cmd: std::iter::once(program.to_string()).chain(args).collect() })
}

/// Find a server program. A path is used as it is. A name is looked for in `node_modules/.bin` of the
/// project folder and of the folders above it (a monorepo), and then in the folders of `PATH`.
pub fn find_program(program: &str, root: &Path) -> Option<PathBuf> {
    if program.contains('/') {
        return Path::new(program).is_file().then(|| PathBuf::from(program));
    }
    let local = root.ancestors().map(|d| d.join("node_modules").join(".bin").join(program));
    let path = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).map(|d| d.join(program));
    local.chain(path).find(|p| p.is_file())
}

/// Settings that a server asks for in the `initialize` message. The Astro server needs the TypeScript
/// folder of the project.
pub fn init_options(key: &str, root: &Path) -> Option<Value> {
    if key != "astro" {
        return None;
    }
    let lib = root.ancestors().map(|d| d.join("node_modules").join("typescript").join("lib")).find(|p| p.is_dir())?;
    Some(json!({"typescript": {"tsdk": lib.to_string_lossy()}}))
}

/// How to install a server, for the message when it is missing.
fn install_hint(program: &str) -> Option<&'static str> {
    Some(match program {
        "astro-ls" => "npm i -g @astrojs/language-server",
        "typescript-language-server" => "npm i -g typescript-language-server typescript",
        "pyright-langserver" => "npm i -g pyright",
        "vue-language-server" => "npm i -g @vue/language-server",
        "svelteserver" => "npm i -g svelte-language-server",
        "vscode-css-language-server" | "vscode-html-language-server" | "vscode-json-language-server" => "npm i -g vscode-langservers-extracted",
        "yaml-language-server" => "npm i -g yaml-language-server",
        "bash-language-server" => "npm i -g bash-language-server",
        "intelephense" => "npm i -g intelephense",
        "rust-analyzer" => "rustup component add rust-analyzer",
        "gopls" => "go install golang.org/x/tools/gopls@latest",
        "clangd" | "sourcekit-lsp" => "brew install llvm",
        "jdtls" => "brew install jdtls",
        "kotlin-language-server" => "brew install kotlin-language-server",
        "ruby-lsp" => "gem install ruby-lsp",
        "lua-language-server" => "brew install lua-language-server",
        "zls" => "brew install zls",
        "csharp-ls" => "dotnet tool install -g csharp-ls",
        "elixir-ls" => "brew install elixir-ls",
        "haskell-language-server-wrapper" => "ghcup install hls",
        "ocamllsp" => "opam install ocaml-lsp-server",
        "terraform-ls" => "brew install hashicorp/tap/terraform-ls",
        "dart" => "brew install dart",
        "nil" => "nix profile install nixpkgs#nil",
        "docker-langserver" => "npm i -g dockerfile-language-server-nodejs",
        _ => return None,
    })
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
            State::Missing(p) => match install_hint(p) {
                Some(hint) => format!("LSP: {p} not found. Install: {hint}"),
                None => format!("LSP: {p} not found"),
            },
            State::Running(c) if c.is_ready() => "LSP: on".into(),
            State::Running(_) => "LSP: starting".into(),
            State::Stopped(p) => format!("LSP: {p} stopped"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(file: &str, user: &HashMap<String, User>) -> Option<Spec> {
        spec_for(Path::new(file), user)
    }

    #[test]
    fn every_known_language_has_a_server_and_a_language_id() {
        let none = HashMap::new();
        let s = spec("src/main.rs", &none).unwrap();
        assert_eq!((s.key.as_str(), s.id.as_str(), s.cmd), ("rust", "rust", vec!["rust-analyzer".to_string()]));
        assert_eq!(spec("a.py", &none).unwrap().cmd[1], "--stdio");
        assert_eq!(spec("a.tsx", &none).unwrap().id, "typescriptreact");
        assert_eq!(spec("a.jsx", &none).unwrap().key, "typescript", "one server for JavaScript and TypeScript");
        assert_eq!(spec("a.astro", &none).unwrap().cmd, ["astro-ls", "--stdio"]);
        for (file, key, id) in [
            ("a.vue", "vue", "vue"), ("a.svelte", "svelte", "svelte"), ("a.html", "html", "html"), ("a.scss", "css", "scss"),
            ("a.json", "json", "json"), ("ci.yml", "yaml", "yaml"), ("run.sh", "bash", "shellscript"), ("A.java", "java", "java"),
            ("a.kt", "kotlin", "kotlin"), ("a.php", "php", "php"), ("Gemfile", "ruby", "ruby"), ("a.lua", "lua", "lua"),
            ("a.zig", "zig", "zig"), ("a.cs", "csharp", "csharp"), ("a.swift", "swift", "swift"), ("a.hpp", "cpp", "cpp"),
            ("Dockerfile", "dockerfile", "dockerfile"), ("main.tf", "terraform", "terraform"), ("a.ex", "elixir", "elixir"),
        ] {
            let s = spec(file, &none).unwrap_or_else(|| panic!("no server for {file}"));
            assert_eq!((s.key.as_str(), s.id.as_str()), (key, id), "{file}");
        }
        assert_eq!(spec("notes.txt", &none), None);
        assert_eq!(spec("A.RS", &none).unwrap().key, "rust", "an extension ignores case");
    }

    #[test]
    fn the_config_changes_a_server_or_adds_a_language() {
        let user = HashMap::from([
            ("go".to_string(), User { command: Some("mygopls".into()), args: vec!["-x".into()], ..User::default() }),
            ("typescript".to_string(), User { args: vec!["--log".into()], ..User::default() }),
            ("gleam".to_string(), User { command: Some("gleam".into()), args: vec!["lsp".into()], extensions: vec!["gleam".into(), ".gleam2".into()], id: None }),
        ]);
        assert_eq!(spec("a.go", &user).unwrap().cmd, ["mygopls", "-x"]);
        assert_eq!(spec("a.ts", &user).unwrap().cmd, ["typescript-language-server", "--log"], "args alone keep the program");
        let s = spec("src/a.gleam", &user).unwrap();
        assert_eq!((s.key.as_str(), s.id.as_str(), s.cmd), ("gleam", "gleam", vec!["gleam".to_string(), "lsp".to_string()]));
        assert_eq!(spec("b.gleam2", &user).unwrap().key, "gleam");
        // A language with extensions and no command has no server.
        let no_command = HashMap::from([("x".to_string(), User { extensions: vec!["xyz".into()], ..User::default() })]);
        assert_eq!(spec("a.xyz", &no_command), None);
    }

    #[test]
    fn a_language_that_the_user_adds_can_take_over_a_known_extension() {
        let user = HashMap::from([("deno".to_string(), User { command: Some("deno".into()), args: vec!["lsp".into()], extensions: vec!["ts".into()], id: Some("typescript".into()) })]);
        let s = spec("a.ts", &user).unwrap();
        assert_eq!((s.key.as_str(), s.id.as_str(), s.cmd[0].as_str()), ("deno", "typescript", "deno"));
    }

    #[test]
    fn a_server_in_the_project_wins_over_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("astro-ls"), "").unwrap();
        let sub = dir.path().join("apps").join("web");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(find_program("astro-ls", dir.path()), Some(bin.join("astro-ls")));
        assert_eq!(find_program("astro-ls", &sub), Some(bin.join("astro-ls")));
        assert_eq!(find_program("zein-no-such-program", dir.path()), None);
        assert_eq!(find_program("sh", dir.path()).map(|p| p.file_name().unwrap().to_owned()), Some("sh".into()));
    }

    #[test]
    fn astro_needs_the_typescript_folder_of_the_project() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(init_options("astro", dir.path()), None);
        let lib = dir.path().join("node_modules").join("typescript").join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let options = init_options("astro", dir.path()).unwrap();
        assert_eq!(options["typescript"]["tsdk"], lib.to_string_lossy().as_ref());
        assert_eq!(init_options("go", dir.path()), None);
    }

    #[test]
    fn a_missing_server_says_how_to_install_it() {
        assert!(State::Missing("astro-ls".into()).label().contains("npm i -g @astrojs/language-server"));
        assert!(State::Missing("gopls".into()).label().contains("go install"));
        assert_eq!(State::Missing("mine".into()).label(), "LSP: mine not found");
    }

    #[test]
    fn every_builtin_program_has_an_install_hint() {
        for b in BUILTIN {
            assert!(install_hint(b.cmd[0]).is_some(), "{} has no hint", b.cmd[0]);
        }
    }

    #[test]
    fn finds_programs() {
        let here = Path::new(".");
        assert!(find_program("sh", here).is_some());
        assert!(find_program("no-such-program-zein", here).is_none());
        assert!(find_program("/bin/sh", here).is_some());
    }
}
