//! The run targets of a project: one list. Three sources fill it.
//!
//! 1. The targets that the editor finds in the project files (Cargo, npm, Make, Go, the open file).
//! 2. The run configurations of JetBrains IDEs (CLion, RustRover, PyCharm, GoLand, WebStorm): the
//!    files in `.run/` and `.idea/runConfigurations/`. The editor only reads them.
//! 3. The targets of the user. They are saved in `.zein/run.toml`. An entry with the id of a
//!    target from source 1 or 2 changes that target. Any other entry is a new target.

use super::icons;
use std::{collections::HashMap, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Origin {
    Detected,
    Ide,
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub id: String,
    pub name: String,
    /// The program and its arguments, as one line.
    pub command: String,
    /// Environment variables as one line: `NAME=value OTHER="a b"`.
    pub env: String,
    /// The working folder. Empty means the project folder.
    pub cwd: String,
    pub origin: Origin,
    /// The user changed this target, or made it.
    pub saved: bool,
}

/// What the terminal must start.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    pub program: String,
    pub args: Vec<String>,
    pub pause: bool,
    /// Run in the edit area, with a pseudo terminal. The bars stay on screen.
    pub embed: bool,
    pub env: Vec<(String, String)>,
    pub dir: Option<PathBuf>,
}

impl Target {
    pub fn run(&self, root: &Path) -> Option<Run> {
        let mut words = split(&self.command).into_iter();
        let program = words.next()?;
        let dir = (!self.cwd.trim().is_empty()).then(|| root.join(self.cwd.trim()));
        Some(Run { program, args: words.collect(), pause: true, embed: false, env: env_pairs(&self.env), dir })
    }
}

/// Split a line into words. Single and double quotes keep spaces. A backslash escapes the next character.
pub(super) fn split(line: &str) -> Vec<String> {
    let (mut out, mut word, mut open, mut quote) = (vec![], String::new(), false, None);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            ('\\', _) => {
                if let Some(n) = chars.next() {
                    word.push(n);
                    open = true;
                }
            }
            (q @ ('"' | '\''), None) => (quote, open) = (Some(q), true),
            (q, Some(r)) if q == r => quote = None,
            (c, None) if c.is_whitespace() => {
                if open {
                    out.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            (c, _) => {
                word.push(c);
                open = true;
            }
        }
    }
    if open {
        out.push(word);
    }
    out
}

/// The opposite of `split`: quote the words that need it.
pub(super) fn join(words: &[String]) -> String {
    let one = |w: &String| {
        if !w.is_empty() && !w.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\')) {
            w.clone()
        } else {
            format!("\"{}\"", w.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    words.iter().map(one).collect::<Vec<_>>().join(" ")
}

pub(super) fn env_pairs(line: &str) -> Vec<(String, String)> {
    split(line).into_iter().filter_map(|w| w.split_once('=').filter(|(k, _)| !k.is_empty()).map(|(k, v)| (k.to_string(), v.to_string()))).collect()
}

fn detected(root: &Path, file: Option<&Path>) -> Vec<Target> {
    icons::targets(file, root).into_iter().map(|t| {
        let command = join(&std::iter::once(t.program.clone()).chain(t.args.clone()).collect::<Vec<_>>());
        Target { id: format!("auto:{}", t.label), name: t.label, command, env: String::new(), cwd: String::new(), origin: Origin::Detected, saved: false }
    }).collect()
}

// ---- JetBrains run configurations ----

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&#10;", "\n").replace("&amp;", "&")
}

/// The `name="value"` pairs inside one XML tag.
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq].rsplit(|c: char| c.is_whitespace() || c == '<').next().unwrap_or("");
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else { break };
        if !name.is_empty() {
            out.insert(name.to_string(), unescape(&after[..end]));
        }
        rest = &after[end + 1..];
    }
    out
}

/// Read one `.run.xml` file. It returns nothing for a type that the editor does not know.
fn jetbrains_file(text: &str, root: &Path, id: &str) -> Option<Target> {
    let mut main: Option<HashMap<String, String>> = None;
    let (mut options, mut env) = (HashMap::new(), vec![]);
    for tag in text.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        let word = tag.split_whitespace().next().unwrap_or("");
        let a = attributes(tag);
        match word {
            "configuration" if main.is_none() => main = Some(a),
            "option" => {
                if let (Some(n), Some(v)) = (a.get("name"), a.get("value")) {
                    options.insert(n.clone(), v.clone());
                }
            }
            "env" => {
                if let (Some(n), Some(v)) = (a.get("name"), a.get("value")) {
                    env.push(format!("{n}={}", join(std::slice::from_ref(v))));
                }
            }
            _ => {}
        }
    }
    let main = main?;
    let get = |k: &str| options.get(k).map(|v| expand(v, root)).filter(|v| !v.is_empty());
    let words = |s: Option<String>| s.map(|s| split(&s)).unwrap_or_default();
    let (command, cwd) = match main.get("type")?.as_str() {
        "CargoCommandRunConfiguration" => (
            join(&["cargo".to_string()]) + " " + &get("command").or_else(|| get("COMMAND"))?,
            get("workingDirectory"),
        ),
        "ShConfigurationType" => {
            let script = get("SCRIPT_PATH")?;
            let mut line = vec![get("INTERPRETER_PATH").unwrap_or_else(|| "sh".into()), script];
            line.extend(words(get("SCRIPT_OPTIONS")));
            (join(&line), get("SCRIPT_WORKING_DIRECTORY"))
        }
        "PythonConfigurationType" => {
            let mut line = vec![get("SDK_HOME").unwrap_or_else(|| "python3".into()), get("SCRIPT_NAME")?];
            line.extend(words(get("PARAMETERS")));
            (join(&line), get("WORKING_DIRECTORY"))
        }
        _ => return None,
    };
    let cwd = cwd.map(|c| Path::new(&c).strip_prefix(root).map_or(c.clone(), |r| r.display().to_string())).filter(|c| !c.is_empty() && c != ".").unwrap_or_default();
    Some(Target { id: format!("ide:{id}"), name: main.get("name").cloned().unwrap_or_else(|| id.to_string()), command, env: env.join(" "), cwd, origin: Origin::Ide, saved: false })
}

fn expand(value: &str, root: &Path) -> String {
    value.replace("file://", "").replace("$PROJECT_DIR$", &root.display().to_string())
}

fn jetbrains(root: &Path) -> Vec<Target> {
    let mut out = vec![];
    for dir in [root.join(".run"), root.join(".idea").join("runConfigurations")] {
        let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "xml")).collect();
        files.sort();
        for path in files {
            let id = path.file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".xml").trim_end_matches(".run").to_string();
            if let Some(t) = std::fs::read_to_string(&path).ok().and_then(|text| jetbrains_file(&text, root, &id)) {
                out.push(t);
            }
        }
    }
    out
}

// ---- The file of the user: `.zein/run.toml` ----

fn saved_path(root: &Path) -> PathBuf {
    root.join(".zein").join("run.toml")
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

fn unquote(s: &str) -> Option<String> {
    let s = s.trim().strip_prefix('"')?.strip_suffix('"')?;
    let (mut out, mut chars) = (String::new(), s.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    Some(out)
}

pub(super) fn parse_saved(text: &str) -> Vec<Target> {
    let mut out: Vec<Target> = vec![];
    for line in text.lines().map(str::trim) {
        if line == "[[target]]" {
            out.push(Target { id: String::new(), name: String::new(), command: String::new(), env: String::new(), cwd: String::new(), origin: Origin::Custom, saved: true });
        } else if let (Some(t), Some((k, v))) = (out.last_mut(), line.split_once('=')) {
            let Some(v) = unquote(v) else { continue };
            match k.trim() {
                "id" => t.id = v,
                "name" => t.name = v,
                "command" => t.command = v,
                "env" => t.env = v,
                "cwd" => t.cwd = v,
                _ => {}
            }
        }
    }
    out.retain(|t| !t.id.is_empty());
    out
}

fn saved_text(list: &[Target]) -> String {
    let mut out = String::from("# Run targets of zein. Edit them here or in the editor (Shift+F5).\n");
    for t in list {
        out += &format!("\n[[target]]\nid = {}\nname = {}\ncommand = {}\nenv = {}\ncwd = {}\n", quote(&t.id), quote(&t.name), quote(&t.command), quote(&t.env), quote(&t.cwd));
    }
    out
}

fn load_saved(root: &Path) -> Vec<Target> {
    std::fs::read_to_string(saved_path(root)).map(|t| parse_saved(&t)).unwrap_or_default()
}

fn write_saved(root: &Path, list: &[Target]) -> std::io::Result<()> {
    let path = saved_path(root);
    if list.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(path.parent().unwrap_or(root))?;
    std::fs::write(path, saved_text(list))
}

/// Save a target of the user, or the change of a found target.
pub(super) fn save(root: &Path, target: &Target) -> std::io::Result<()> {
    let mut list = load_saved(root);
    let mut target = target.clone();
    target.saved = true;
    match list.iter_mut().find(|t| t.id == target.id) {
        Some(slot) => *slot = target,
        None => list.push(target),
    }
    write_saved(root, &list)
}

/// Delete a target of the user, or undo the change of a found target.
pub(super) fn forget(root: &Path, id: &str) -> std::io::Result<()> {
    let mut list = load_saved(root);
    list.retain(|t| t.id != id);
    write_saved(root, &list)
}

/// An id for a new target of the user.
pub(super) fn new_id(list: &[Target]) -> String {
    let n = list.iter().filter_map(|t| t.id.strip_prefix("custom:")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
    format!("custom:{n}")
}

/// Put the sources together. The open file comes first, then the found targets, the IDE targets and the targets of the user.
pub(super) fn all(file: Option<&Path>, root: &Path) -> Vec<Target> {
    merge(detected(root, file).into_iter().chain(jetbrains(root)).collect(), load_saved(root))
}

fn merge(mut list: Vec<Target>, saved: Vec<Target>) -> Vec<Target> {
    for s in saved {
        if let Some(t) = list.iter_mut().find(|t| t.id == s.id) {
            (t.name, t.command, t.env, t.cwd, t.saved) = (s.name, s.command, s.env, s.cwd, true);
        } else if !s.id.starts_with("auto:") && !s.id.starts_with("ide:") {
            list.push(s);
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str, command: &str) -> Target {
        Target { id: id.into(), name: id.into(), command: command.into(), env: String::new(), cwd: String::new(), origin: Origin::Detected, saved: false }
    }

    #[test]
    fn a_line_splits_into_words_with_quotes() {
        assert_eq!(split("cargo run --release"), ["cargo", "run", "--release"]);
        assert_eq!(split(r#"python "my file.py" 'a b' c\ d"#), ["python", "my file.py", "a b", "c d"]);
        assert_eq!(split(r#"echo """#), ["echo", ""]);
        assert!(split("   ").is_empty());
    }

    #[test]
    fn join_is_the_opposite_of_split() {
        for words in [vec!["a", "b c", "d\"e", ""], vec!["x"], vec!["back\\slash"]] {
            let words: Vec<String> = words.into_iter().map(String::from).collect();
            assert_eq!(split(&join(&words)), words);
        }
    }

    #[test]
    fn a_target_becomes_a_command_with_env_and_folder() {
        let mut t = target("custom:1", "cargo run --bin \"my tool\" -- -v");
        t.env = "RUST_LOG=debug NAME=\"a b\" broken".into();
        t.cwd = "sub".into();
        let run = t.run(Path::new("/p")).unwrap();
        assert_eq!((run.program.as_str(), run.args.as_slice()), ("cargo", ["run", "--bin", "my tool", "--", "-v"].map(String::from).as_slice()));
        assert_eq!(run.env, [("RUST_LOG".to_string(), "debug".to_string()), ("NAME".to_string(), "a b".to_string())]);
        assert_eq!(run.dir, Some(PathBuf::from("/p/sub")));
        t.command = "  ".into();
        assert!(t.run(Path::new("/p")).is_none());
    }

    #[test]
    fn the_file_of_the_user_round_trips() {
        let mut a = target("custom:1", "make \"all\"");
        a.name = "Make \\ all".into();
        a.env = "A=1".into();
        a.cwd = "dir".into();
        a.origin = Origin::Custom;
        a.saved = true;
        let b = Target { origin: Origin::Custom, saved: true, ..target("auto:cargo run", "cargo run --release") };
        let back = parse_saved(&saved_text(&[a.clone(), b.clone()]));
        assert_eq!(back, [a, b]);
    }

    #[test]
    fn saved_entries_change_found_targets_or_add_new_ones() {
        let found = vec![target("auto:cargo run", "cargo run"), target("ide:Test", "cargo test")];
        let mut changed = target("auto:cargo run", "cargo run --release");
        changed.name = "Release".into();
        let custom = Target { origin: Origin::Custom, ..target("custom:1", "./deploy.sh") };
        let gone = target("auto:npm run dev", "npm run dev");
        let list = merge(found, vec![changed, custom, gone]);
        assert_eq!(list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["auto:cargo run", "ide:Test", "custom:1"]);
        assert_eq!((list[0].name.as_str(), list[0].command.as_str(), list[0].saved), ("Release", "cargo run --release", true));
        assert!(!list[1].saved);
    }

    #[test]
    fn save_and_forget_use_the_project_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = target("custom:1", "./go.sh");
        t.origin = Origin::Custom;
        save(dir.path(), &t).unwrap();
        t.command = "./other.sh".into();
        save(dir.path(), &t).unwrap();
        let list = load_saved(dir.path());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].command, "./other.sh");
        assert_eq!(new_id(&list), "custom:2");
        forget(dir.path(), "custom:1").unwrap();
        assert!(!dir.path().join(".zein").join("run.toml").exists());
        forget(dir.path(), "custom:1").unwrap();
    }

    #[test]
    fn jetbrains_cargo_shell_and_python_configurations() {
        let root = Path::new("/p");
        let cargo = r#"<component name="ProjectRunConfigurationManager">
  <configuration default="false" name="Run &amp; test" type="CargoCommandRunConfiguration" factoryName="Cargo Command">
    <option name="command" value="test --release" />
    <option name="workingDirectory" value="file://$PROJECT_DIR$/sub" />
    <envs><env name="RUST_LOG" value="debug" /><env name="X" value="a b" /></envs>
    <method v="2" />
  </configuration>
</component>"#;
        let t = jetbrains_file(cargo, root, "Run").unwrap();
        assert_eq!((t.id.as_str(), t.name.as_str(), t.command.as_str()), ("ide:Run", "Run & test", "cargo test --release"));
        assert_eq!((t.cwd.as_str(), t.origin), ("sub", Origin::Ide));
        assert_eq!(env_pairs(&t.env), [("RUST_LOG".to_string(), "debug".to_string()), ("X".to_string(), "a b".to_string())]);

        let sh = r#"<configuration name="deploy" type="ShConfigurationType">
  <option name="SCRIPT_PATH" value="$PROJECT_DIR$/deploy.sh" />
  <option name="SCRIPT_OPTIONS" value="--fast" />
  <option name="INTERPRETER_PATH" value="/bin/bash" />
</configuration>"#;
        assert_eq!(jetbrains_file(sh, root, "deploy").unwrap().command, "/bin/bash /p/deploy.sh --fast");

        let py = r#"<configuration name="app" type="PythonConfigurationType">
  <option name="SCRIPT_NAME" value="$PROJECT_DIR$/app.py" />
  <option name="PARAMETERS" value="--port 80" />
</configuration>"#;
        assert_eq!(jetbrains_file(py, root, "app").unwrap().command, "python3 /p/app.py --port 80");

        assert!(jetbrains_file(r#"<configuration name="x" type="JarApplication"></configuration>"#, root, "x").is_none());
        assert!(jetbrains_file("not xml", root, "x").is_none());
    }

    #[test]
    fn the_found_targets_of_a_project_have_commands_and_stable_ids() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(dir.path().join(".run")).unwrap();
        std::fs::write(dir.path().join(".run").join("Fast.run.xml"), r#"<configuration name="Fast" type="CargoCommandRunConfiguration"><option name="command" value="run --release" /></configuration>"#).unwrap();
        let list = all(Some(Path::new("a.py")), dir.path());
        let ids: Vec<_> = list.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids[0], "auto:python3 a.py");
        assert!(ids.contains(&"auto:cargo run") && ids.contains(&"ide:Fast"), "{ids:?}");
    }
}
