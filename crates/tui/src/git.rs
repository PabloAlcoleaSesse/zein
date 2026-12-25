//! Git marks for the gutter and the sidebar. It runs the `git` program and reads its output.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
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
}

pub enum Reply {
    Status(HashMap<PathBuf, char>),
    Branch(String),
    Marks { doc: u64, version: u64, marks: Vec<(usize, Mark)> },
    Files(u64, Vec<String>),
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
            while let Ok(req) = jobs.recv() {
                let reply = match req {
                    Request::Status => {
                        if done.send(Reply::Status(status())).is_err() || done.send(Reply::Branch(branch())).is_err() {
                            return;
                        }
                        continue;
                    }
                    Request::Marks { doc, version, path, text } => Reply::Marks { doc, version, marks: file_marks(&path, &text) },
                    Request::Files(id) => Reply::Files(id, list_project_files()),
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

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Compare the open text with Git without writing to the working tree.
fn file_marks(path: &Path, text: &Text) -> Vec<(usize, Mark)> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return vec![];
    };
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let old = git(dir, &["show", &format!("HEAD:./{name}")])
        .or_else(|| git(dir, &["show", &format!(":./{name}")]));
    old.map_or_else(Vec::new, |old| diff_marks(&old, &text.to_string(), text.len_lines() - 1))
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
}
