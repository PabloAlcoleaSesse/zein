//! Search for text in many files. It is used by the project search.

use std::{
    borrow::Cow,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// Files above this size (in bytes) are skipped.
const MAX_FILE: u64 = 2_000_000;

pub struct Hit {
    /// The file, as it was given to `search`.
    pub path: String,
    /// Zero-based line and column. The column counts chars.
    pub line: usize,
    pub col: usize,
    /// The line without its indent, cut to 200 chars.
    pub text: String,
}

/// Call `on_hit` for the first match on each line of each file. Binary files and big files are
/// skipped. A query without capital letters ignores case. It stops after `max_hits` hits, or
/// when `cancel` is set. The query must be one line.
pub fn search(
    root: &Path,
    files: &[String],
    query: &str,
    max_hits: usize,
    cancel: &AtomicBool,
    mut on_hit: impl FnMut(Hit),
) {
    if query.is_empty() || query.contains('\n') {
        return;
    }
    let fold = !query.chars().any(|c| c.is_ascii_uppercase());
    let needle = if fold {
        query.to_ascii_lowercase()
    } else {
        query.to_string()
    };
    let mut found = 0;
    for rel in files {
        if cancel.load(Ordering::Relaxed) || found >= max_hits {
            return;
        }
        let path = root.join(rel);
        if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        if bytes[..bytes.len().min(8000)].contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        // Lower-casing ASCII keeps every byte offset the same.
        let hay: Cow<str> = if fold {
            Cow::Owned(text.to_ascii_lowercase())
        } else {
            Cow::Borrowed(&text)
        };
        let (mut line, mut pos, mut line_start, mut last_hit) = (0, 0, 0, None);
        for (i, _) in hay.match_indices(&needle) {
            line += text.as_bytes()[pos..i]
                .iter()
                .filter(|&&b| b == b'\n')
                .count();
            if let Some(p) = text[pos..i].rfind('\n') {
                line_start = pos + p + 1;
            }
            pos = i;
            if last_hit == Some(line) {
                continue;
            }
            last_hit = Some(line);
            let line_end = text[i..].find('\n').map_or(text.len(), |p| i + p);
            let shown: String = text[line_start..line_end]
                .trim_end_matches('\r')
                .trim_start()
                .chars()
                .take(200)
                .collect();
            on_hit(Hit {
                path: rel.clone(),
                line,
                col: text[line_start..i].chars().count(),
                text: shown,
            });
            found += 1;
            if found >= max_hits || cancel.load(Ordering::Relaxed) {
                return;
            }
        }
    }
}
