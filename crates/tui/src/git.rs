//! Git marks for the gutter and the sidebar. It runs the `git` program and reads its output.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};
use similar::{DiffTag, TextDiff};
use zein_core::Text;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Added,
    Modified,
    Deleted,
}

/// A question for the git thread.
pub enum Request {
    Status,
    Marks { doc: u64, version: u64, path: PathBuf, text: Text },
    Files(u64),
    /// Who wrote a line. `text` is the text in the editor when it differs from the file on disk.
    Blame { doc: u64, version: u64, line: usize, path: PathBuf, text: Option<String> },
    Op(Op),
}

/// A job for the commit views. Each one gets exactly one `Reply::Op`.
pub enum Op {
    Refresh,
    Stage(Vec<String>),
    Unstage(Vec<String>),
    Commit(String),
    Diff { path: String, staged: bool },
    Log,
}

/// The answer to an `Op`. `changed` is true when Git itself changed, so the marks and the status are stale.
#[derive(Default)]
pub struct Done {
    pub error: Option<String>,
    pub note: String,
    pub changes: Option<Vec<Change>>,
    pub diff: Option<(String, bool, String)>,
    pub log: Option<Vec<Entry>>,
    pub changed: bool,
}

pub enum Reply {
    Status(HashMap<PathBuf, char>),
    Branch(String),
    Marks { doc: u64, version: u64, marks: Vec<(usize, Mark)> },
    Files(u64, Vec<String>),
    Blame { doc: u64, version: u64, line: usize, blame: Option<Blame> },
    Op(Done),
}

/// Runs `git` on its own thread, so the editor never waits for it.
pub struct Worker {
    tx: Sender<Request>,
    rx: Receiver<Reply>,
}

impl Worker {
    pub fn new() -> Self {
        let (tx, jobs) = channel::<Request>();
        let (done, rx) = channel::<Reply>();
        thread::spawn(move || {
            let mut heads = Heads::default();
            while let Ok(req) = jobs.recv() {
                let reply = match req {
                    Request::Status => {
                        heads.clear();
                        if done.send(Reply::Status(status())).is_err() || done.send(Reply::Branch(branch())).is_err() {
                            return;
                        }
                        continue;
                    }
                    Request::Marks { doc, version, path, text } => Reply::Marks { doc, version, marks: file_marks(&path, &text, &mut heads) },
                    Request::Files(id) => Reply::Files(id, list_project_files()),
                    Request::Blame { doc, version, line, path, text } => Reply::Blame { doc, version, line, blame: blame(Path::new("."), &path, line + 1, text.as_deref()) },
                    Request::Op(op) => {
                        heads.clear();
                        Reply::Op(do_op(Path::new("."), op))
                    }
                };
                if done.send(reply).is_err() {
                    return;
                }
            }
        });
        Self { tx, rx }
    }

    pub fn request(&self, req: Request) {
        let _ = self.tx.send(req);
    }

    pub fn replies(&self) -> impl Iterator<Item = Reply> + '_ {
        self.rx.try_iter()
    }
}

/// Who last changed a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blame {
    pub hash: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
    pub summary: String,
}

impl Blame {
    /// The line is not in a commit yet.
    pub fn uncommitted(&self) -> bool {
        self.hash.bytes().all(|b| b == b'0')
    }
}

/// Read the output of `git blame --porcelain` for one line.
pub fn parse_blame(out: &str) -> Option<Blame> {
    let mut lines = out.lines();
    let hash = lines.next()?.split(' ').next().filter(|h| h.len() >= 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))?.to_string();
    let (mut author, mut time, mut summary) = (String::new(), 0, String::new());
    for l in lines {
        if let Some(v) = l.strip_prefix("author ") {
            author = v.to_string();
        } else if let Some(v) = l.strip_prefix("author-time ") {
            time = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("summary ") {
            summary = v.to_string();
        } else if l.starts_with('\t') {
            break;
        }
    }
    Some(Blame { hash, author, time, summary })
}

/// "3 days ago". `secs` is how long ago.
pub fn relative_time(secs: i64) -> String {
    let (n, unit) = match secs {
        i64::MIN..=59 => return "just now".into(),
        60..=3_599 => (secs / 60, "minute"),
        3_600..=86_399 => (secs / 3_600, "hour"),
        86_400..=2_591_999 => (secs / 86_400, "day"),
        2_592_000..=31_535_999 => (secs / 2_592_000, "month"),
        _ => (secs / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The text for the status bar.
pub fn blame_text(b: &Blame, now: i64) -> String {
    if b.uncommitted() {
        return "Not committed yet".into();
    }
    format!("{}, {} · {}", b.author, relative_time(now - b.time), b.summary)
}

/// Run `git blame` for the line `line` (counting from 1) of `path`. With `contents`, Git blames that text and not the file.
pub fn blame(dir: &Path, path: &Path, line: usize, contents: Option<&str>) -> Option<Blame> {
    use std::io::Write;
    let range = format!("{line},{line}");
    let mut cmd = command(dir);
    cmd.args(["blame", "--porcelain", "-L", &range]);
    if contents.is_some() {
        cmd.args(["--contents", "-"]);
    }
    cmd.arg("--").arg(path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    if let Some(text) = contents {
        let text = text.to_string();
        // A thread writes the text, so that a big file cannot block the pipes.
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
    } else {
        drop(stdin);
    }
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| parse_blame(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// The name of the current branch. Empty outside a Git project.
fn branch() -> String {
    git(Path::new("."), &["rev-parse", "--abbrev-ref", "HEAD"]).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn diff_marks(old: &str, new: &str, last_line: usize) -> Vec<(usize, Mark)> {
    let mut out = vec![];
    if old == new {
        return out;
    }
    for op in TextDiff::from_lines(old, new).ops() {
        let rows = op.new_range();
        match op.tag() {
            DiffTag::Equal => {}
            DiffTag::Delete => out.push((rows.start.min(last_line), Mark::Deleted)),
            DiffTag::Insert => out.extend(rows.map(|l| (l, Mark::Added))),
            DiffTag::Replace => out.extend(rows.map(|l| (l, Mark::Modified))),
        }
    }
    out
}

/// Entries of `git status --porcelain -z`: `(path, status char)`.
pub fn parse_status(out: &str) -> Vec<(String, char)> {
    let mut entries = out.split('\0');
    let mut v = vec![];
    while let Some(e) = entries.next() {
        let mut c = e.chars();
        let (Some(x), Some(y)) = (c.next(), c.next()) else { continue };
        let path = e.get(3..).unwrap_or("");
        if x == 'R' || x == 'C' {
            entries.next(); // the old name
        }
        v.push((path.to_string(), if y == ' ' { x } else { y }));
    }
    v
}

/// One changed file. `index` is the staged letter and `tree` is the letter of the working tree. A blank means no change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub index: char,
    pub tree: char,
}

impl Change {
    pub fn staged(&self) -> bool {
        !matches!(self.index, ' ' | '?' | 'U')
    }

    pub fn unstaged(&self) -> bool {
        self.tree != ' ' || self.index == 'U'
    }
}

pub fn parse_changes(out: &str) -> Vec<Change> {
    let mut entries = out.split('\0');
    let mut v = vec![];
    while let Some(e) = entries.next() {
        let mut c = e.chars();
        let (Some(index), Some(tree)) = (c.next(), c.next()) else { continue };
        if matches!(index, 'R' | 'C') || matches!(tree, 'R' | 'C') {
            entries.next(); // the old name
        }
        v.push(Change { path: e.get(3..).unwrap_or("").to_string(), index, tree });
    }
    v
}

/// Every changed file of the repository that holds `dir`, with untracked files listed one by one.
pub fn changes(dir: &Path) -> Vec<Change> {
    git(dir, &["status", "--porcelain=v1", "-z", "-uall"]).map_or_else(Vec::new, |out| parse_changes(&out))
}

/// A `git` command for the background work. A repository that comes from someone else can name
/// programs in its config (`core.fsmonitor`, `diff.external`, a `textconv` filter). The editor reads
/// the repository when the user opens a folder, so it must not start them. `--no-optional-locks`
/// also keeps the editor from taking the index lock while the user runs Git.
fn command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C"]).arg(dir);
    c
}

/// Run `git` and return its text. An error holds the text that Git printed.
fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(dir).args(args).output().map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.status.success() {
        Ok(text(&out.stdout))
    } else {
        Err([text(&out.stderr), text(&out.stdout)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n"))
    }
}

/// The paths are relative to the top of the repository, as `changes` gives them.
fn specs(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| format!(":(top,literal){p}")).collect()
}

pub fn stage(dir: &Path, paths: &[String]) -> Result<(), String> {
    let specs = specs(paths);
    let args: Vec<&str> = ["add", "-A", "--"].into_iter().chain(specs.iter().map(String::as_str)).collect();
    run(dir, &args).map(drop)
}

pub fn unstage(dir: &Path, paths: &[String]) -> Result<(), String> {
    let specs = specs(paths);
    let args: Vec<&str> = ["reset", "-q", "--"].into_iter().chain(specs.iter().map(String::as_str)).collect();
    run(dir, &args).map(drop)
}

/// Commit what is staged. The answer is the first line that Git prints.
pub fn commit(dir: &Path, message: &str) -> Result<String, String> {
    if message.trim().is_empty() {
        return Err("Write a commit message.".into());
    }
    run(dir, &["commit", "-q", "-m", message.trim()])?;
    Ok(run(dir, &["log", "-1", "--format=%h %s"]).unwrap_or_default())
}

/// The diff of one file, as text. An untracked file shows all its lines as added.
pub fn diff(dir: &Path, path: &str, staged: bool) -> String {
    let spec = format!(":(top,literal){path}");
    let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", &spec]);
    let text = run(dir, &args).unwrap_or_default();
    if !text.is_empty() || staged {
        return text;
    }
    // No tracked change: show a new file. `--no-index` exits with 1 when the files differ.
    let Ok(top) = run(dir, &["rev-parse", "--show-toplevel"]) else { return text };
    let out = command(Path::new(&top)).args(["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-index", "--", "/dev/null", path]).output();
    out.map_or(text, |o| String::from_utf8_lossy(&o.stdout).trim_end().to_string())
}

fn do_op(dir: &Path, op: Op) -> Done {
    let mut done = Done { changed: !matches!(op, Op::Refresh), ..Done::default() };
    let result = match op {
        Op::Refresh => Ok(String::new()),
        Op::Stage(paths) => stage(dir, &paths).map(|()| String::new()),
        Op::Unstage(paths) => unstage(dir, &paths).map(|()| String::new()),
        Op::Commit(message) => commit(dir, &message),
        Op::Diff { path, staged } => {
            let text = diff(dir, &path, staged);
            done.diff = Some((path, staged, text));
            return done;
        }
        Op::Log => {
            done.log = Some(log(dir, 300));
            return done;
        }
    };
    match result {
        Ok(note) => done.note = note,
        Err(e) => (done.error, done.changed) = (Some(e), false),
    }
    done.changes = Some(changes(dir));
    done
}

/// One row of the commit graph. A row that holds only lines between commits has an empty `hash`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub graph: String,
    pub hash: String,
    pub refs: String,
    pub subject: String,
    pub author: String,
    pub when: String,
}

pub fn log(dir: &Path, limit: usize) -> Vec<Entry> {
    let limit = limit.to_string();
    let args = ["log", "--graph", "--all", "--topo-order", "--decorate=short", "-n", &limit, "--abbrev=7", "--format=%x1f%h%x1f%D%x1f%s%x1f%an%x1f%ar"];
    run(dir, &args).map_or_else(|_| vec![], |out| out.lines().map(parse_entry).collect())
}

fn parse_entry(line: &str) -> Entry {
    let mut parts = line.split('\x1f');
    let graph = parts.next().unwrap_or("").to_string();
    let mut next = || parts.next().unwrap_or("").to_string();
    Entry { graph, hash: next(), refs: next(), subject: next(), author: next(), when: next() }
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = command(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The committed text of the files that the user edits. Each file costs one `git show` process, so
/// the worker keeps the text until Git changes or the status is read again.
#[derive(Default)]
struct Heads(HashMap<PathBuf, Option<String>>);

impl Heads {
    fn clear(&mut self) {
        self.0.clear();
    }

    fn get(&mut self, path: &Path) -> Option<&str> {
        self.0.entry(path.to_path_buf()).or_insert_with(|| {
            let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
            let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
            git(dir, &["show", &format!("HEAD:./{name}")]).or_else(|| git(dir, &["show", &format!(":./{name}")]))
        }).as_deref()
    }
}

/// Compare the open text with Git without writing to the working tree.
fn file_marks(path: &Path, text: &Text, heads: &mut Heads) -> Vec<(usize, Mark)> {
    heads.get(path).map_or_else(Vec::new, |old| diff_marks(old, &text.to_string(), text.len_lines() - 1))
}

/// Project files relative to the current folder. Respect `.gitignore` in Git projects.
pub fn list_project_files() -> Vec<String> {
    const MAX: usize = 100_000;
    if let Some(out) = git(Path::new("."), &["ls-files", "-z", "-co", "--exclude-standard"]) {
        return out.split_terminator('\0').take(MAX).map(String::from).collect();
    }
    let (mut out, mut dirs) = (vec![], vec![PathBuf::from(".")]);
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(path);
            } else {
                out.push(path.strip_prefix(".").unwrap_or(&path).display().to_string());
                if out.len() == MAX {
                    out.sort();
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// Status of the files below the current folder, and of the folders that hold them.
/// Keys are paths relative to the current folder.
pub fn status() -> HashMap<PathBuf, char> {
    let here = Path::new(".");
    let (Some(out), Some(prefix)) = (git(here, &["status", "--porcelain", "-z"]), git(here, &["rev-parse", "--show-prefix"])) else {
        return HashMap::new();
    };
    let prefix = prefix.trim();
    let mut map = HashMap::new();
    for (path, c) in parse_status(&out) {
        let Some(rel) = path.strip_prefix(prefix) else { continue };
        let rel = PathBuf::from(rel.trim_end_matches('/'));
        for dir in rel.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
            map.entry(dir.to_path_buf()).or_insert('M');
        }
        map.insert(rel, c);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_marks_added_modified_and_deleted_lines() {
        assert_eq!(
            diff_marks("a\nb\nc\nd\ne\nf\ng\n", "a\nnew\nb\nchanged\nd\nf\ng\n", 7),
            vec![
                (1, Mark::Added),
                (3, Mark::Modified),
                (5, Mark::Deleted),
            ]
        );
    }

    #[test]
    fn a_deletion_at_the_top_marks_the_first_line() {
        assert_eq!(diff_marks("a\nb\nc\n", "c\n", 1), vec![(0, Mark::Deleted)]);
    }

    #[test]
    fn unchanged_text_has_no_marks() {
        assert!(diff_marks("", "", 0).is_empty());
        assert!(diff_marks("a\n", "a\n", 1).is_empty());
    }

    #[test]
    fn status_reads_porcelain_z_output() {
        let out = " M src/a.rs\0?? new file.txt\0A  b.rs\0R  new.rs\0old.rs\0D  gone.rs\0";
        assert_eq!(
            parse_status(out),
            vec![
                ("src/a.rs".to_string(), 'M'),
                ("new file.txt".to_string(), '?'),
                ("b.rs".to_string(), 'A'),
                ("new.rs".to_string(), 'R'),
                ("gone.rs".to_string(), 'D'),
            ]
        );
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for args in [&["init", "-q"][..], &["config", "user.name", "Test"], &["config", "user.email", "test@example.com"], &["config", "commit.gpgsign", "false"]] {
            assert!(git(dir.path(), args).is_some(), "git {args:?}");
        }
        dir
    }

    fn put(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn summary(dir: &Path) -> Vec<(String, char, char)> {
        changes(dir).into_iter().map(|c| (c.path, c.index, c.tree)).collect()
    }

    #[test]
    fn changes_keep_the_staged_and_the_unstaged_letter() {
        let out = " M a.rs\0M  b.rs\0MM c.rs\0?? new file.txt\0R  new.rs\0old.rs\0 D e.rs\0D  f.rs\0";
        let got: Vec<_> = parse_changes(out).into_iter().map(|c| (c.path.clone(), c.index, c.tree, c.staged(), c.unstaged())).collect();
        assert_eq!(
            got,
            vec![
                ("a.rs".to_string(), ' ', 'M', false, true),
                ("b.rs".to_string(), 'M', ' ', true, false),
                ("c.rs".to_string(), 'M', 'M', true, true),
                ("new file.txt".to_string(), '?', '?', false, true),
                ("new.rs".to_string(), 'R', ' ', true, false),
                ("e.rs".to_string(), ' ', 'D', false, true),
                ("f.rs".to_string(), 'D', ' ', true, false),
            ]
        );
    }

    /// A cloned repository can name programs in `.git/config`. Git must not start them when the editor opens the folder.
    #[test]
    #[cfg(unix)]
    fn a_hostile_git_config_does_not_start_programs() {
        use std::os::unix::fs::PermissionsExt;
        let repo = repo();
        let dir = repo.path();
        let marker = dir.join("..").join(format!("marker-{}", dir.file_name().unwrap().to_string_lossy()));
        let script = dir.join("..").join(format!("script-{}.sh", dir.file_name().unwrap().to_string_lossy()));
        std::fs::write(&script, format!("#!/bin/sh\ntouch '{}'\ncat \"$2\" 2>/dev/null\n", marker.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        put(dir, "a.txt", "one\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: first").unwrap();
        put(dir, "a.txt", "two\n");
        put(dir, ".gitattributes", "a.txt diff=conv\n");
        let program = script.display().to_string();
        for (key, value) in [("core.fsmonitor", program.as_str()), ("diff.external", program.as_str()), ("diff.conv.textconv", program.as_str())] {
            run(dir, &["config", key, value]).unwrap();
        }
        let _ = changes(dir);
        let _ = diff(dir, "a.txt", false);
        let _ = diff(dir, "a.txt", true);
        let _ = git(dir, &["status", "--porcelain"]);
        let _ = file_marks(&dir.join("a.txt"), &Text::from("two\n"), &mut Heads::default());
        let started = marker.exists();
        let _ = std::fs::remove_file(&marker);
        let _ = std::fs::remove_file(&script);
        assert!(!started, "git started a program from the config of the repository");
    }

    #[test]
    fn the_text_of_head_is_read_once_until_the_cache_is_cleared() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "one\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: first").unwrap();
        let file = dir.join("a.txt");
        let mut heads = Heads::default();
        let new = Text::from("two\n");
        assert_eq!(file_marks(&file, &new, &mut heads), vec![(0, Mark::Modified)]);
        // Commit the new text behind the cache. The cache still holds the old text.
        put(dir, "a.txt", "two\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: second").unwrap();
        assert_eq!(file_marks(&file, &new, &mut heads), vec![(0, Mark::Modified)], "the text came from the cache");
        heads.clear();
        assert!(file_marks(&file, &new, &mut heads).is_empty(), "a new read sees the commit");
        assert_eq!(file_marks(&dir.join("missing.txt"), &new, &mut heads), vec![]);
    }

    #[test]
    fn stage_unstage_and_commit_a_file() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "src/a b.txt", "one\n");
        assert_eq!(summary(dir), vec![("src/a b.txt".to_string(), '?', '?')]);
        stage(dir, &["src/a b.txt".to_string()]).unwrap();
        assert_eq!(summary(dir), vec![("src/a b.txt".to_string(), 'A', ' ')]);
        unstage(dir, &["src/a b.txt".to_string()]).unwrap();
        assert_eq!(summary(dir), vec![("src/a b.txt".to_string(), '?', '?')]);
        stage(dir, &["src/a b.txt".to_string()]).unwrap();
        commit(dir, "feat: add a file\n\nWith a body.").unwrap();
        assert!(changes(dir).is_empty());
        assert_eq!(git(dir, &["log", "-1", "--format=%s"]).unwrap().trim(), "feat: add a file");
        // A staged edit and an unstaged edit of one file.
        put(dir, "src/a b.txt", "two\n");
        stage(dir, &["src/a b.txt".to_string()]).unwrap();
        put(dir, "src/a b.txt", "three\n");
        assert_eq!(summary(dir), vec![("src/a b.txt".to_string(), 'M', 'M')]);
        unstage(dir, &["src/a b.txt".to_string()]).unwrap();
        assert_eq!(summary(dir), vec![("src/a b.txt".to_string(), ' ', 'M')]);
    }

    #[test]
    fn a_deleted_file_can_be_staged() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "x\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: add").unwrap();
        fs::remove_file(dir.join("a.txt")).unwrap();
        assert_eq!(summary(dir), vec![("a.txt".to_string(), ' ', 'D')]);
        stage(dir, &["a.txt".to_string()]).unwrap();
        assert_eq!(summary(dir), vec![("a.txt".to_string(), 'D', ' ')]);
    }

    #[test]
    fn a_commit_without_a_message_or_without_changes_is_an_error() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "x\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        assert!(commit(dir, "  \n").is_err());
        commit(dir, "feat: add").unwrap();
        let err = commit(dir, "feat: nothing").unwrap_err();
        assert!(err.contains("nothing"), "{err}");
    }

    #[test]
    fn the_diff_shows_the_staged_and_the_unstaged_side() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "one\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: add").unwrap();
        put(dir, "a.txt", "two\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        put(dir, "a.txt", "three\n");
        let staged = diff(dir, "a.txt", true);
        let unstaged = diff(dir, "a.txt", false);
        assert!(staged.contains("-one") && staged.contains("+two") && !staged.contains("three"), "{staged}");
        assert!(unstaged.contains("-two") && unstaged.contains("+three"), "{unstaged}");
        put(dir, "new.txt", "fresh\n");
        assert!(diff(dir, "new.txt", false).contains("+fresh"));
    }

    #[test]
    fn the_log_shows_a_graph_of_the_branches() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "1\n");
        stage(dir, &["a.txt".to_string()]).unwrap();
        commit(dir, "feat: one").unwrap();
        git(dir, &["switch", "-q", "-c", "topic"]).unwrap();
        put(dir, "b.txt", "2\n");
        stage(dir, &["b.txt".to_string()]).unwrap();
        commit(dir, "feat: two").unwrap();
        let lines = log(dir, 50);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].graph.contains('*') && lines[0].subject == "feat: two", "{lines:?}");
        assert!(lines[0].refs.contains("topic"), "{lines:?}");
        assert_eq!(lines[1].subject, "feat: one");
        assert_eq!(lines[0].hash.len(), 7);
    }

    #[test]
    fn a_job_answers_with_the_new_list_of_changes() {
        let repo = repo();
        let dir = repo.path();
        put(dir, "a.txt", "x\n");
        let done = do_op(dir, Op::Stage(vec!["a.txt".into()]));
        assert!(done.error.is_none() && done.changed);
        assert_eq!(done.changes.unwrap()[0].index, 'A');
        let done = do_op(dir, Op::Commit("feat: add".into()));
        assert_eq!(done.note.split_once(' ').unwrap().1, "feat: add");
        assert!(done.changes.unwrap().is_empty());
        let done = do_op(dir, Op::Commit("feat: again".into()));
        assert!(done.error.is_some() && !done.changed);
        assert_eq!(do_op(dir, Op::Log).log.unwrap().len(), 1);
    }

    const PORCELAIN: &str = "3f1c2a9d4b5e6f708192a3b4c5d6e7f8091a2b3c 7 12 1\n\
author Ana García\nauthor-mail <ana@example.com>\nauthor-time 1700000000\nauthor-tz +0100\n\
committer Ana\ncommitter-time 1700000000\nsummary Fix the parser: handle empty input\nprevious 0a1b 1\nfilename src/a.rs\n\tlet x = 1;\n";

    #[test]
    fn blame_reads_the_porcelain_form() {
        let b = parse_blame(PORCELAIN).unwrap();
        assert_eq!(b.hash, "3f1c2a9d4b5e6f708192a3b4c5d6e7f8091a2b3c");
        assert_eq!((b.author.as_str(), b.time), ("Ana García", 1_700_000_000));
        assert_eq!(b.summary, "Fix the parser: handle empty input");
        assert!(!b.uncommitted());
        assert!(parse_blame("").is_none());
        assert!(parse_blame("fatal: no such path").is_none());
    }

    #[test]
    fn a_line_that_is_not_committed_has_the_zero_hash() {
        let out = format!("{} 3 3 1\nauthor Not Committed Yet\nauthor-time 1700000000\nsummary Version of a.rs from a.rs\nfilename a.rs\n\tx\n", "0".repeat(40));
        let b = parse_blame(&out).unwrap();
        assert!(b.uncommitted());
        assert_eq!(blame_text(&b, 1_700_000_100), "Not committed yet");
    }

    #[test]
    fn blame_text_shows_who_when_and_why() {
        let b = parse_blame(PORCELAIN).unwrap();
        assert_eq!(blame_text(&b, 1_700_000_000 + 3 * 86_400), "Ana García, 3 days ago · Fix the parser: handle empty input");
    }

    #[test]
    fn times_read_like_people_say_them() {
        let ago = |secs| relative_time(secs);
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(30), "just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(59 * 60), "59 minutes ago");
        assert_eq!(ago(3_600), "1 hour ago");
        assert_eq!(ago(23 * 3_600), "23 hours ago");
        assert_eq!(ago(86_400), "1 day ago");
        assert_eq!(ago(29 * 86_400), "29 days ago");
        assert_eq!(ago(40 * 86_400), "1 month ago");
        assert_eq!(ago(200 * 86_400), "6 months ago");
        assert_eq!(ago(400 * 86_400), "1 year ago");
        assert_eq!(ago(900 * 86_400), "2 years ago");
    }

    #[test]
    fn blame_in_a_real_repository_follows_unsaved_text() {
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git").args(["-C"]).arg(dir.path()).args(["-c", "user.name=Tess", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        run(&["init", "-q"]);
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
        run(&["add", "a.txt"]);
        run(&["commit", "-q", "-m", "first lines"]);
        let b = blame(dir.path(), Path::new("a.txt"), 1, None).unwrap();
        assert_eq!((b.author.as_str(), b.summary.as_str()), ("Tess", "first lines"));
        // The editor holds text that is not on disk: a new line 2 is not committed, and "two" moved to line 3.
        let text = "one\nnew\ntwo\n";
        assert!(blame(dir.path(), Path::new("a.txt"), 2, Some(text)).unwrap().uncommitted());
        assert_eq!(blame(dir.path(), Path::new("a.txt"), 3, Some(text)).unwrap().summary, "first lines");
        assert!(blame(dir.path(), Path::new("missing.txt"), 1, None).is_none());
    }
}
