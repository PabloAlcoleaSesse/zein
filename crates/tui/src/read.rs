//! Read a Markdown file with the `leaf` reader. The reader runs in the edit area. The bars stay on screen.

use super::App;
use std::path::Path;

pub(super) fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdx"))
}

/// Is `program` a file in a folder of `PATH`?
pub(super) fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

impl App {
    pub(super) fn read_markdown(&mut self) {
        let d = &self.docs[self.active];
        let Some(path) = d.buf.path.clone().filter(|p| is_markdown(p)) else {
            self.msg = "Only a Markdown file can be read.".into();
            return;
        };
        if d.buf.is_dirty() {
            self.msg = "Save the file first (Ctrl+S). Then read it.".into();
        } else if !on_path("leaf") {
            self.msg = "Cannot find the leaf command. Install leaf to read Markdown.".into();
        } else {
            self.run_request = Some(super::targets::Run { program: "leaf".into(), args: vec![path.display().to_string()], pause: false, embed: true, env: vec![], dir: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markdown_file_ends_with_a_markdown_extension() {
        assert!(is_markdown(Path::new("docs/README.md")));
        assert!(is_markdown(Path::new("a.MARKDOWN")));
        assert!(!is_markdown(Path::new("main.rs")));
        assert!(!is_markdown(Path::new("md")));
    }

    #[test]
    fn a_program_is_found_in_a_folder_of_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("zein-reader-test"), "").unwrap();
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![dir.path().to_path_buf()];
        paths.extend(std::env::split_paths(&old));
        // SAFETY: no other test reads or writes PATH.
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
        assert!(on_path("zein-reader-test"));
        assert!(!on_path("zein-no-such-program"));
        unsafe { std::env::set_var("PATH", old) };
    }
}
