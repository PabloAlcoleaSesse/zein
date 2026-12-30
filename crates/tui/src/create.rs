//! New files and folders, made from the sidebar or from the command palette. Delete files and folders.

use super::{App, Focus, Node, list_dir, overlay::Overlay};
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

pub(super) struct NameBar {
    pub(super) dir: PathBuf,
    pub(super) text: String,
    pub(super) folder: bool,
}

/// The path of a new entry with the name `name` inside `dir`. The name can hold folders, like `src/new.rs`.
pub(super) fn new_path(dir: &Path, name: &str) -> Result<PathBuf, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name.");
    }
    let relative = Path::new(name);
    if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err("Use a name inside the folder.");
    }
    let path = dir.join(relative);
    if path.exists() {
        return Err("It exists already.");
    }
    Ok(path)
}

/// Make an empty file, or a folder. Make the folders above it too.
pub(super) fn create(path: &Path, folder: bool) -> io::Result<()> {
    if folder {
        return fs::create_dir_all(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new().write(true).create_new(true).open(path).map(drop)
}

/// Delete a file, or a folder with all that it holds.
pub(super) fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

fn expand(dir: &Path, depth: usize, hidden: bool, open: &HashSet<PathBuf>, out: &mut Vec<Node>) {
    for mut node in list_dir(dir, depth, hidden) {
        node.open = node.dir && open.contains(&node.path);
        let (path, is_open) = (node.path.clone(), node.open);
        out.push(node);
        if is_open {
            expand(&path, depth + 1, hidden, open, out);
        }
    }
}

impl App {
    /// Where a new entry goes: in the selected folder of the sidebar, or in the folder of the project.
    fn new_entry_dir(&self) -> PathBuf {
        match self.tree.get(self.sel) {
            Some(n) if self.focus == Focus::Sidebar && n.dir => n.path.clone(),
            Some(n) if self.focus == Focus::Sidebar => n.path.parent().map_or(self.root.clone(), Path::to_path_buf),
            _ => self.root.clone(),
        }
    }

    pub(super) fn ask_new_entry(&mut self, folder: bool) {
        let dir = self.new_entry_dir();
        self.overlay = Some(Overlay::Name(NameBar { dir, text: String::new(), folder }));
    }

    /// Read the list of files again. The open folders stay open, and `show` is made visible.
    pub(super) fn reload_tree(&mut self, show: &Path) {
        let mut open: HashSet<PathBuf> = self.tree.iter().filter(|n| n.open).map(|n| n.path.clone()).collect();
        open.extend(show.ancestors().skip(1).take_while(|p| p.starts_with(&self.root) && *p != self.root).map(Path::to_path_buf));
        let mut tree = vec![];
        expand(&self.root, 0, self.cfg.show_hidden, &open, &mut tree);
        self.tree = tree;
        self.sel = self.tree.iter().position(|n| n.path == show).unwrap_or(0);
    }

    /// Delete a file or a folder of the sidebar. The tabs of the deleted files close.
    pub(super) fn delete_entry(&mut self, path: PathBuf) {
        if let Err(e) = remove(&path) {
            self.msg = format!("Cannot delete it: {e}");
            return;
        }
        for i in (0..self.docs.len()).rev() {
            if self.docs[i].buf.path.as_deref().is_some_and(|p| p.starts_with(&path)) {
                self.close_tab(i, true);
            }
        }
        self.git_stale = true;
        let parent = path.parent().map_or(self.root.clone(), Path::to_path_buf);
        self.reload_tree(&parent);
        self.msg = "Deleted.".into();
    }

    /// Make the entry that the name bar describes. On a problem, keep the bar open and say why.
    pub(super) fn create_entry(&mut self, bar: NameBar) {
        let path = match new_path(&bar.dir, &bar.text) {
            Ok(path) => path,
            Err(why) => {
                self.msg = why.into();
                self.overlay = Some(Overlay::Name(bar));
                return;
            }
        };
        if let Err(e) = create(&path, bar.folder) {
            self.msg = format!("Cannot create it: {e}");
            self.overlay = Some(Overlay::Name(bar));
            return;
        }
        self.git_stale = true;
        self.reload_tree(&path);
        if !bar.folder {
            self.open_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_must_stay_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(new_path(d, "a.txt"), Ok(d.join("a.txt")));
        assert_eq!(new_path(d, "  src/new.rs "), Ok(d.join("src/new.rs")));
        assert!(new_path(d, "").is_err());
        assert!(new_path(d, "   ").is_err());
        assert!(new_path(d, "/etc/passwd").is_err());
        assert!(new_path(d, "../out.txt").is_err());
        assert!(new_path(d, "a/../../b").is_err());
    }

    #[test]
    fn a_name_that_exists_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("here.txt"), "x").unwrap();
        assert_eq!(new_path(dir.path(), "here.txt"), Err("It exists already."));
    }

    #[test]
    fn create_makes_an_empty_file_with_its_folders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/c.txt");
        create(&path, false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"");
        assert!(create(&path, false).is_err()); // never overwrite
    }

    #[test]
    fn remove_deletes_a_file_or_a_folder_with_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "x").unwrap();
        remove(&file).unwrap();
        assert!(!file.exists());
        let folder = dir.path().join("x/y");
        create(&folder, true).unwrap();
        fs::write(folder.join("b.txt"), "x").unwrap();
        remove(&dir.path().join("x")).unwrap();
        assert!(!dir.path().join("x").exists());
        assert!(remove(&file).is_err());
    }

    #[test]
    fn create_makes_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x/y");
        create(&path, true).unwrap();
        assert!(path.is_dir());
    }
}
