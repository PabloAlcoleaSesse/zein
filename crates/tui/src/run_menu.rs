//! The run-target menu (Shift+F5): a list in the middle of the screen. Pick a target to run it,
//! or edit it: name, command, environment variables and working folder.

use super::{App, overlay::Overlay, targets::{self, Origin, Target}, width};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

/// The rows of the edit view. The first four are text fields. Then come Save (4) and Save and run (5).
const FIELDS: [&str; 4] = ["Name", "Command", "Environment", "Working folder"];
const SAVE_AND_RUN: usize = 5;

pub(super) struct Edit {
    pub target: Target,
    pub field: usize,
    /// The text of the field while the user types it.
    pub input: Option<String>,
}

pub(super) struct TargetsUi {
    pub list: Vec<Target>,
    pub sel: usize,
    pub edit: Option<Edit>,
    /// The id of the target that F5 runs.
    pub current: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Do {
    Nothing,
    Close,
    Run(Target),
    /// Save the target. The flag says: run it after.
    Save(Target, bool),
    /// Delete a target of the user, or undo the change of a found target.
    Forget(String),
}

impl Edit {
    fn value(&self, field: usize) -> &str {
        let t = &self.target;
        [&t.name, &t.command, &t.env, &t.cwd][field]
    }

    fn set(&mut self, field: usize, text: String) {
        let t = &mut self.target;
        *[&mut t.name, &mut t.command, &mut t.env, &mut t.cwd][field] = text;
    }
}

impl TargetsUi {
    pub fn new(list: Vec<Target>, current: Option<String>) -> Self {
        let sel = current.as_ref().and_then(|id| list.iter().position(|t| &t.id == id)).unwrap_or(0);
        Self { list, sel, edit: None, current }
    }

    pub fn select(&mut self, row: usize) {
        match &mut self.edit {
            Some(e) if e.input.is_none() && row <= SAVE_AND_RUN => e.field = row,
            None if row < self.list.len() => self.sel = row,
            _ => {}
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Do {
        if let Some(edit) = &mut self.edit {
            if let Some(text) = &mut edit.input {
                match code {
                    KeyCode::Char(c) => text.push(c),
                    KeyCode::Backspace => {
                        text.pop();
                    }
                    KeyCode::Enter => {
                        let text = edit.input.take().unwrap_or_default();
                        edit.set(edit.field, text);
                    }
                    KeyCode::Esc => edit.input = None,
                    _ => {}
                }
                return Do::Nothing;
            }
            match code {
                KeyCode::Up => edit.field = edit.field.saturating_sub(1),
                KeyCode::Down => edit.field = (edit.field + 1).min(SAVE_AND_RUN),
                KeyCode::Enter if edit.field < FIELDS.len() => edit.input = Some(edit.value(edit.field).to_string()),
                KeyCode::Enter => return Do::Save(edit.target.clone(), edit.field == SAVE_AND_RUN),
                KeyCode::Esc => self.edit = None,
                _ => {}
            }
            return Do::Nothing;
        }
        match code {
            KeyCode::Up => self.sel = self.sel.saturating_sub(1),
            KeyCode::Down => self.sel = (self.sel + 1).min(self.list.len().saturating_sub(1)),
            KeyCode::Enter => return self.list.get(self.sel).cloned().map_or(Do::Nothing, Do::Run),
            KeyCode::Char('e') => {
                if let Some(t) = self.list.get(self.sel) {
                    self.edit = Some(Edit { target: t.clone(), field: 1, input: None });
                }
            }
            KeyCode::Char('n') => {
                let target = Target { id: targets::new_id(&self.list), name: "New target".into(), command: String::new(), env: String::new(), cwd: String::new(), origin: Origin::Custom, saved: false };
                self.edit = Some(Edit { target, field: 1, input: Some(String::new()) });
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(t) = self.list.get(self.sel).filter(|t| t.saved) {
                    return Do::Forget(t.id.clone());
                }
            }
            KeyCode::Esc => return Do::Close,
            _ => {}
        }
        Do::Nothing
    }

    pub fn dialog(&self, height: u16) -> Value {
        let shown = height.saturating_sub(9).max(1) as usize;
        if let Some(edit) = &self.edit {
            if let Some(text) = &edit.input {
                return json!({"kind":"prompt","title":FIELDS[edit.field],"query":text,"hint":"Enter OK   Esc Cancel"});
            }
            let dash = |s: &str, empty: &str| if s.is_empty() { empty.to_string() } else { width::crop(s, 40).to_string() };
            let mut rows: Vec<[String; 2]> = (0..FIELDS.len()).map(|i| {
                let empty = if i == 3 { "project folder" } else { "none" };
                [FIELDS[i].to_string(), dash(edit.value(i), empty)]
            }).collect();
            rows.push(["Save".into(), String::new()]);
            rows.push(["Save and run".into(), String::new()]);
            let title = if edit.target.saved || edit.target.origin != Origin::Custom { "Edit target" } else { "New target" };
            return json!({"kind":"settings","title":title,"sub":"Saved in .zein/run.toml","hint":"↑↓ Move   Enter Change   Esc Back","rows":rows,"selected":edit.field,"offset":0});
        }
        let offset = (self.sel + 1).saturating_sub(shown);
        let mut rows: Vec<[String; 2]> = self.list.iter().skip(offset).take(shown).map(|t| {
            let mark = if self.current.as_deref() == Some(t.id.as_str()) { "✓" } else { " " };
            let tag = match (t.origin, t.saved) {
                (Origin::Custom, _) => "  (yours)",
                (Origin::Ide, false) => "  (IDE)",
                (Origin::Ide, true) => "  (IDE, edited)",
                (_, true) => "  (edited)",
                _ => "",
            };
            [format!("{mark} {}{tag}", t.name), width::crop(&t.command, 34).to_string()]
        }).collect();
        if rows.is_empty() {
            rows.push(["No targets yet".into(), "press N".into()]);
        }
        json!({"kind":"settings","title":"Run targets","sub":"This project","hint":"Enter Run  E Edit  N New  D Reset  Esc","rows":rows,"selected":self.sel - offset.min(self.sel),"offset":0})
    }
}

impl App {
    /// Open the menu. It lists the found targets, the IDE targets and the targets of the user.
    pub(super) fn target_menu(&mut self) {
        let file = self.docs[self.active].buf.path.clone();
        let list = targets::all(file.as_deref(), &self.root);
        let current = self.target.as_ref().map(|t| t.id.clone()).or_else(|| list.first().map(|t| t.id.clone()));
        self.overlay = Some(Overlay::Targets(Box::new(TargetsUi::new(list, current))));
    }

    /// Run a target and make it the target of F5.
    pub(super) fn start_target(&mut self, t: Target) {
        match t.run(&self.root) {
            Some(run) => {
                self.msg = format!("Run: {}", t.name);
                self.run_request = Some(run);
                self.target = Some(t);
            }
            None => self.msg = "The command of this target is empty.".into(),
        }
    }

    pub(super) fn targets_key(&mut self, k: KeyEvent) {
        let Some(Overlay::Targets(mut ui)) = self.overlay.take() else { return };
        if matches!(k.code, KeyCode::Char(_)) && k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            self.overlay = Some(Overlay::Targets(ui));
            return;
        }
        match ui.key(k.code) {
            Do::Close => return,
            Do::Nothing => {}
            Do::Run(t) => return self.start_target(t),
            Do::Save(t, run) => {
                if t.command.trim().is_empty() {
                    self.msg = "The command is empty.".into();
                } else if let Err(e) = targets::save(&self.root, &t) {
                    self.msg = format!("Cannot save the target: {e}");
                } else {
                    self.target_stale = true;
                    if self.target.as_ref().is_some_and(|c| c.id == t.id) {
                        self.target = Some(Target { saved: true, ..t.clone() });
                    }
                    if run {
                        return self.start_target(Target { saved: true, ..t });
                    }
                    self.reload_targets(&mut ui, Some(&t.id));
                }
            }
            Do::Forget(id) => {
                if let Err(e) = targets::forget(&self.root, &id) {
                    self.msg = format!("Cannot change the target: {e}");
                } else {
                    self.target_stale = true;
                    if self.target.as_ref().is_some_and(|c| c.id == id) {
                        self.target = None;
                    }
                    self.reload_targets(&mut ui, None);
                }
            }
        }
        self.overlay = Some(Overlay::Targets(ui));
    }

    fn reload_targets(&self, ui: &mut TargetsUi, keep: Option<&str>) {
        let file = self.docs[self.active].buf.path.clone();
        ui.list = targets::all(file.as_deref(), &self.root);
        ui.edit = None;
        ui.current = self.target.as_ref().map(|t| t.id.clone()).or_else(|| ui.list.first().map(|t| t.id.clone()));
        ui.sel = keep.and_then(|id| ui.list.iter().position(|t| t.id == id)).unwrap_or(ui.sel).min(ui.list.len().saturating_sub(1));
    }

    /// The target that F5 runs, if the user chose none: the first of the list. The list is read from the disk,
    /// so the result is kept until the file or the targets change.
    pub(super) fn refresh_default_target(&mut self) {
        let file = self.docs[self.active].buf.path.clone();
        if self.target_stale || self.target_for.as_ref() != Some(&file) {
            self.target_default = targets::all(file.as_deref(), &self.root).into_iter().next();
            self.target_for = Some(file);
            self.target_stale = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str, command: &str, saved: bool) -> Target {
        Target { id: id.into(), name: id.into(), command: command.into(), env: String::new(), cwd: String::new(), origin: Origin::Detected, saved }
    }

    fn ui() -> TargetsUi {
        TargetsUi::new(vec![target("a", "cargo run", false), target("b", "cargo test", true)], Some("b".into()))
    }

    fn type_text(ui: &mut TargetsUi, text: &str) {
        text.chars().for_each(|c| assert_eq!(ui.key(KeyCode::Char(c)), Do::Nothing));
    }

    #[test]
    fn the_list_starts_on_the_current_target_and_enter_runs_it() {
        let mut ui = ui();
        assert_eq!(ui.sel, 1);
        ui.key(KeyCode::Up);
        assert_eq!(ui.key(KeyCode::Enter), Do::Run(target("a", "cargo run", false)));
        assert_eq!(ui.key(KeyCode::Esc), Do::Close);
    }

    #[test]
    fn only_a_changed_target_can_be_reset() {
        let mut ui = ui();
        ui.key(KeyCode::Up);
        assert_eq!(ui.key(KeyCode::Char('d')), Do::Nothing);
        ui.key(KeyCode::Down);
        assert_eq!(ui.key(KeyCode::Delete), Do::Forget("b".into()));
    }

    #[test]
    fn edit_a_field_and_save() {
        let mut ui = ui();
        ui.key(KeyCode::Char('e'));
        assert_eq!(ui.edit.as_ref().unwrap().field, 1);
        ui.key(KeyCode::Enter);
        for _ in 0..4 {
            ui.key(KeyCode::Backspace);
        }
        type_text(&mut ui, "build");
        assert_eq!(ui.key(KeyCode::Enter), Do::Nothing);
        assert_eq!(ui.edit.as_ref().unwrap().target.command, "cargo build");
        ui.key(KeyCode::Down);
        ui.key(KeyCode::Enter);
        type_text(&mut ui, "A=1");
        ui.key(KeyCode::Enter);
        for _ in 0..2 {
            ui.key(KeyCode::Down);
        }
        let Do::Save(t, run) = ui.key(KeyCode::Enter) else { panic!("save") };
        assert_eq!((t.command.as_str(), t.env.as_str(), run), ("cargo build", "A=1", false));
        ui.key(KeyCode::Down);
        assert!(matches!(ui.key(KeyCode::Enter), Do::Save(_, true)));
    }

    #[test]
    fn esc_cancels_the_input_then_leaves_the_edit_view_then_closes() {
        let mut ui = ui();
        ui.key(KeyCode::Char('e'));
        ui.key(KeyCode::Enter);
        type_text(&mut ui, "zzz");
        ui.key(KeyCode::Esc);
        assert_eq!(ui.edit.as_ref().unwrap().target.command, "cargo test");
        assert!(ui.edit.as_ref().unwrap().input.is_none());
        ui.key(KeyCode::Esc);
        assert!(ui.edit.is_none());
        assert_eq!(ui.key(KeyCode::Esc), Do::Close);
    }

    #[test]
    fn a_new_target_gets_a_new_id_and_asks_for_its_command() {
        let mut ui = ui();
        ui.key(KeyCode::Char('n'));
        let e = ui.edit.as_ref().unwrap();
        assert_eq!((e.target.id.as_str(), e.target.origin, e.field), ("custom:1", Origin::Custom, 1));
        assert_eq!(e.input.as_deref(), Some(""));
        type_text(&mut ui, "./run.sh");
        ui.key(KeyCode::Enter);
        assert_eq!(ui.edit.as_ref().unwrap().target.command, "./run.sh");
    }

    #[test]
    fn the_dialogs_show_the_rows() {
        let mut ui = ui();
        let d = ui.dialog(30);
        assert_eq!(d["kind"], "settings");
        assert_eq!(d["rows"][1][0], "✓ b  (edited)");
        assert_eq!(d["selected"], 1);
        ui.key(KeyCode::Char('e'));
        assert_eq!(ui.dialog(30)["rows"][1], json!(["Command", "cargo test"]));
        ui.key(KeyCode::Enter);
        assert_eq!(ui.dialog(30)["kind"], "prompt");
        assert_eq!(TargetsUi::new(vec![], None).dialog(30)["rows"][0][0], "No targets yet");
    }
}
