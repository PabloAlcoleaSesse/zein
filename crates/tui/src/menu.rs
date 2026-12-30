//! Small menus: the right-click menus.

use super::{App, Focus, keys::Cmd, overlay::Overlay, read};
use std::path::PathBuf;

/// What a row of a menu does.
pub(super) enum Act {
    Cmd(Cmd),
    /// Make a tab the active tab, then run a command.
    Tab(usize, Cmd),
    /// Open a file, or open or close a folder of the sidebar.
    Entry(usize),
    CopyPath(PathBuf),
    /// Ask to delete a file or a folder of the sidebar.
    AskDelete(PathBuf, (u16, u16)),
    Delete(PathBuf),
    Nothing,
}

pub(super) struct Menu {
    pub(super) rows: Vec<(String, Act)>,
    pub(super) sel: usize,
    /// Where the corner of the menu goes. `None`: below the run button.
    pub(super) at: Option<(u16, u16)>,
}

impl Menu {
    /// The command that a row runs.
    pub(super) fn command(&self, i: usize) -> Option<Cmd> {
        match &self.rows[i].1 {
            Act::Cmd(c) | Act::Tab(_, c) => Some(*c),
            _ => None,
        }
    }
}

/// Menu rows that run commands.
fn command_rows(list: &[(Cmd, &str)]) -> Vec<(String, Act)> {
    list.iter().map(|&(c, label)| (label.to_string(), Act::Cmd(c))).collect()
}

impl App {
    pub(super) fn menu_act(&mut self, act: Act) {
        match act {
            Act::Cmd(c) => self.run(c, false),
            Act::Tab(i, c) if i < self.docs.len() => {
                self.select_tab(i);
                self.run(c, false);
            }
            Act::Entry(i) if i < self.tree.len() => {
                self.sel = i;
                self.activate(i);
            }
            Act::CopyPath(p) => {
                self.clip = p.display().to_string();
                self.copy = true;
                self.msg = "Path copied.".into();
            }
            Act::AskDelete(path, at) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let rows = vec![(format!("Delete {name} for good"), Act::Delete(path.clone())), ("Cancel".into(), Act::Nothing)];
                self.overlay = Some(Overlay::Menu(Menu { rows, sel: 1, at: Some(at) }));
            }
            Act::Delete(path) => self.delete_entry(path),
            _ => {}
        }
    }

    /// The right-click menu of a place in the sidebar or in the editor.
    pub(super) fn context_menu(&mut self, x: u16, y: u16) {
        if self.start.is_some() || self.overlay.is_some() {
            return;
        }
        let at = Some((x, y));
        let mut rows = vec![];
        if self.sidebar && self.side_area.contains(x, y) {
            let i = self.side_off + (y - self.side_area.y) as usize;
            let Some(node) = self.tree.get(i) else { return };
            self.focus = Focus::Sidebar;
            self.sel = i;
            let first = match (node.dir, node.open) {
                (false, _) => "Open",
                (true, false) => "Open folder",
                (true, true) => "Close folder",
            };
            rows.push((first.to_string(), Act::Entry(i)));
            rows.extend(command_rows(&[(Cmd::NewFile, "New file"), (Cmd::NewFolder, "New folder")]));
            rows.push(("Copy path".into(), Act::CopyPath(node.path.clone())));
            rows.push(("Delete".into(), Act::AskDelete(node.path.clone(), (x, y))));
        } else if let Some(i) = self.pane_rects.iter().position(|r| r.contains(x, y)) {
            if i != self.pane {
                self.focus_pane(i);
            }
            self.focus = Focus::Editor;
            if self.doc().buf.selection().is_none() {
                self.place_cursor(x, y, false);
            }
            rows = command_rows(&[
                (Cmd::Cut, "Cut"), (Cmd::Copy, "Copy"), (Cmd::Paste, "Paste"), (Cmd::SelectAll, "Select all"),
                (Cmd::Find, "Find"), (Cmd::Definition, "Go to definition"), (Cmd::Hover, "Show information"),
            ]);
            if self.doc().buf.path.as_deref().is_some_and(read::is_markdown) {
                rows.push(("Read with leaf".into(), Act::Cmd(Cmd::Read)));
            }
        } else {
            return;
        }
        self.overlay = Some(Overlay::Menu(Menu { rows, sel: 0, at }));
    }

    /// The right-click menu of a tab.
    pub(super) fn tab_menu(&mut self, i: usize, x: u16, y: u16) {
        if self.start.is_some() || self.overlay.is_some() || i >= self.docs.len() {
            return;
        }
        let mut rows = vec![("Save".to_string(), Act::Tab(i, Cmd::Save)), ("Close tab".into(), Act::Tab(i, Cmd::CloseTab))];
        if let Some(path) = &self.docs[i].buf.path {
            if read::is_markdown(path) {
                rows.push(("Read with leaf".into(), Act::Tab(i, Cmd::Read)));
            }
            rows.push(("Copy path".into(), Act::CopyPath(path.clone())));
        }
        self.overlay = Some(Overlay::Menu(Menu { rows, sel: 0, at: Some((x, y)) }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_row_shows_the_key_of_its_command() {
        let menu = Menu { rows: command_rows(&[(Cmd::Save, "Save"), (Cmd::Settings, "Settings")]), sel: 0, at: None };
        let app = App::new(vec![], crate::config::Config::parse("").0);
        assert_eq!(app.key_label(menu.command(0).unwrap()), "Ctrl+S");
        assert_eq!(app.key_label(menu.command(1).unwrap()), "");
    }
}
