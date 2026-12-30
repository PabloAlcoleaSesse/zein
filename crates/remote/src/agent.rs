//! The helper program. It does what the editor asks, inside one root folder, and nothing else.
//!
//! A path may not leave the root: no `..`, and a link that points outside is refused. The check runs just
//! before the use, so a program on that computer could still race it. The helper runs with the rights of
//! the user, so it gives nobody more than that user already has. The check stops mistakes and a
//! wrong editor, not an attacker on the same account.

use crate::{Kind, MAGIC, VERSION, wire};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

struct Root {
    given: PathBuf,
    canon: PathBuf,
}

fn outside() -> String {
    "the path is outside the project".to_string()
}

impl Root {
    /// The real path for `path`, or an error text.
    fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        if path.contains('\0') {
            return Err("the path has a NUL character".into());
        }
        let p = Path::new(path);
        if p.components().any(|c| c == Component::ParentDir) {
            return Err(outside());
        }
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.canon.join(p)
        };
        if !full.starts_with(&self.canon) && !full.starts_with(&self.given) {
            return Err(outside());
        }
        // The deepest part that exists must be inside the root once its links are followed.
        let mut probe = full.as_path();
        loop {
            match fs::canonicalize(probe) {
                Ok(real) => {
                    if real.starts_with(&self.canon) {
                        return Ok(full);
                    }
                    return Err(outside());
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => match probe.parent() {
                    Some(up) => probe = up,
                    None => return Err(outside()),
                },
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

fn kind_of(t: fs::FileType) -> Kind {
    if t.is_symlink() {
        Kind::Link
    } else if t.is_dir() {
        Kind::Dir
    } else if t.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}

fn mtime(m: &fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

fn text(v: &Value, key: &str) -> Result<String, String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("the request has no \"{key}\""))
}

fn io_text(e: io::Error) -> String {
    e.to_string()
}

/// Save `bytes` as `path` in one step: a temporary file in the same folder, and then a rename.
fn save(path: &Path, bytes: &[u8], expected: Option<u64>) -> Result<u64, String> {
    let current = fs::metadata(path).ok();
    if let Some(want) = expected
        && current.as_ref().map(mtime) != Some(want)
    {
        return Err("the file changed on the server since you read it".into());
    }
    let dir = path.parent().ok_or("the path has no folder")?;
    fs::create_dir_all(dir).map_err(io_text)?;
    let tmp = dir.join(format!(".zein-tmp-{}", std::process::id()));
    let result = (|| -> io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        if let Some(m) = &current {
            f.set_permissions(m.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    fs::metadata(path).map(|m| mtime(&m)).map_err(io_text)
}

enum Answer {
    Json(Value),
    Blob(Value, Vec<u8>),
}

fn handle(root: &Root, req: &Value, blob: Option<Vec<u8>>) -> Result<Answer, String> {
    let op = text(req, "op")?;
    let path = || root.resolve(&text(req, "path")?);
    Ok(Answer::Json(match op.as_str() {
        "hello" => {
            json!({"version": VERSION, "root": root.canon.to_string_lossy(), "os": std::env::consts::OS, "arch": std::env::consts::ARCH})
        }
        "stat" => {
            let m = fs::metadata(path()?).map_err(io_text)?;
            json!({"kind": kind_of(m.file_type()).name(), "size": m.len(), "mtime": mtime(&m)})
        }
        "list" => {
            let mut entries = vec![];
            for e in fs::read_dir(path()?).map_err(io_text)?.flatten() {
                let (Ok(t), Some(name)) =
                    (e.file_type(), e.file_name().to_str().map(str::to_string))
                else {
                    continue;
                };
                entries.push(json!({"name": name, "kind": kind_of(t).name()}));
            }
            json!({ "entries": entries })
        }
        "read" => {
            let path = path()?;
            let m = fs::metadata(&path).map_err(io_text)?;
            if m.len() > wire::MAX_BLOB as u64 {
                return Err("the file is too big".into());
            }
            let bytes = fs::read(&path).map_err(io_text)?;
            return Ok(Answer::Blob(json!({"mtime": mtime(&m)}), bytes));
        }
        "write" => {
            let path = path()?;
            let expected = req.get("mtime").and_then(Value::as_u64);
            json!({"mtime": save(&path, &blob.ok_or("the request has no content")?, expected)?})
        }
        other => return Err(format!("the helper does not know \"{other}\"")),
    }))
}

/// Answer the requests from `input` until it ends. `root` is the only folder that the client can reach.
pub fn serve(root: &Path, input: impl Read, mut output: impl Write) -> io::Result<()> {
    let canon = fs::canonicalize(root)?;
    let root = Root {
        given: root.to_path_buf(),
        canon,
    };
    let mut input = BufReader::new(input);
    output.write_all(MAGIC)?;
    output.flush()?;
    while let Some(req) = wire::read_frame(&mut input)? {
        // The content of a write follows its frame. Read it now, so the stream stays in step after an error.
        let blob = if req.get("op").and_then(Value::as_str) == Some("write") {
            Some(wire::read_blob(&mut input)?)
        } else {
            None
        };
        match handle(&root, &req, blob) {
            Ok(Answer::Json(mut v)) => {
                v["ok"] = json!(true);
                wire::write_frame(&mut output, &v)?;
            }
            Ok(Answer::Blob(mut v, bytes)) => {
                v["ok"] = json!(true);
                wire::write_frame(&mut output, &v)?;
                wire::write_blob(&mut output, &bytes)?;
            }
            Err(error) => wire::write_frame(&mut output, &json!({"ok": false, "error": error}))?,
        }
    }
    Ok(())
}
