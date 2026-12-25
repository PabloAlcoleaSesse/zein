//! Lua plugins.
//!
//! A plugin is a `.lua` file. It calls the `zein` API when it loads:
//!
//! - `zein.command(name, fn)` adds a command to the palette.
//! - `zein.on(event, fn)` runs `fn` on an event. The events are `"open"` and `"save"`. They give the path.
//! - `zein.notify(text)` shows a message.
//! - `zein.buffer.text()`, `.selection()` (or nil), `.path()` (or nil) and `.cursor()` (line, column; both start at 1) read the active file.
//! - `zein.buffer.insert(text)` replaces the selection, or inserts at the cursor.
//! - `zein.version` is the version of the editor.
//!
//! Plugins do not change the buffer themselves. They queue `Action`s, and the editor applies them
//! after the call. A plugin is trusted code, like the config of any editor: it can use `io` and `os`.

use mlua::{Function, Lua, RegistryKey};
use std::{cell::RefCell, collections::HashMap, fs, path::Path, rc::Rc};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Replace the selection with this text, or insert it at the cursor.
    Insert(String),
    Notify(String),
}

/// What a plugin can see of the active file during a call.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub text: String,
    pub selection: Option<String>,
    pub path: Option<String>,
    /// Cursor line and column. They start at 1.
    pub line: usize,
    pub col: usize,
}

#[derive(Default)]
struct State {
    snap: Snapshot,
    actions: Vec<Action>,
    commands: Vec<(String, RegistryKey)>,
    hooks: HashMap<String, Vec<RegistryKey>>,
}

pub struct Host {
    lua: Lua,
    state: Rc<RefCell<State>>,
}

impl Default for Host {
    fn default() -> Self {
        Self::new()
    }
}

impl Host {
    pub fn new() -> Host {
        let lua = Lua::new();
        let state = Rc::new(RefCell::new(State::default()));
        Self::install(&lua, &state).expect("the zein API is valid");
        Host { lua, state }
    }

    fn install(lua: &Lua, state: &Rc<RefCell<State>>) -> mlua::Result<()> {
        let zein = lua.create_table()?;
        zein.set("version", env!("CARGO_PKG_VERSION"))?;

        let st = state.clone();
        zein.set(
            "command",
            lua.create_function(move |lua, (name, f): (String, Function)| {
                st.borrow_mut()
                    .commands
                    .push((name, lua.create_registry_value(f)?));
                Ok(())
            })?,
        )?;
        let st = state.clone();
        zein.set(
            "on",
            lua.create_function(move |lua, (event, f): (String, Function)| {
                st.borrow_mut()
                    .hooks
                    .entry(event)
                    .or_default()
                    .push(lua.create_registry_value(f)?);
                Ok(())
            })?,
        )?;
        let st = state.clone();
        zein.set(
            "notify",
            lua.create_function(move |_, msg: String| {
                st.borrow_mut().actions.push(Action::Notify(msg));
                Ok(())
            })?,
        )?;

        let buffer = lua.create_table()?;
        let st = state.clone();
        buffer.set(
            "text",
            lua.create_function(move |_, ()| Ok(st.borrow().snap.text.clone()))?,
        )?;
        let st = state.clone();
        buffer.set(
            "selection",
            lua.create_function(move |_, ()| Ok(st.borrow().snap.selection.clone()))?,
        )?;
        let st = state.clone();
        buffer.set(
            "path",
            lua.create_function(move |_, ()| Ok(st.borrow().snap.path.clone()))?,
        )?;
        let st = state.clone();
        buffer.set(
            "cursor",
            lua.create_function(move |_, ()| {
                let s = st.borrow();
                Ok((s.snap.line, s.snap.col))
            })?,
        )?;
        let st = state.clone();
        buffer.set(
            "insert",
            lua.create_function(move |_, text: String| {
                st.borrow_mut().actions.push(Action::Insert(text));
                Ok(())
            })?,
        )?;
        zein.set("buffer", buffer)?;
        lua.globals().set("zein", zein)
    }

    pub fn load_source(&mut self, name: &str, src: &str) -> Result<(), String> {
        self.lua
            .load(src)
            .set_name(name)
            .exec()
            .map_err(|e| e.to_string())
    }

    /// Load every `.lua` file of a folder, in the order of the names. It returns one message for
    /// each file that failed. A missing folder is not an error.
    pub fn load_dir(&mut self, dir: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(dir) else {
            return vec![];
        };
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "lua"))
            .collect();
        files.sort();
        let mut errors = vec![];
        for path in files {
            let name = path
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let result = fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|src| self.load_source(&name, &src));
            if let Err(e) = result {
                errors.push(format!("{name}: {e}"));
            }
        }
        errors
    }

    /// The names of the commands, in the order of registration.
    pub fn commands(&self) -> Vec<String> {
        self.state
            .borrow()
            .commands
            .iter()
            .map(|c| c.0.clone())
            .collect()
    }

    /// Run a command. It returns the actions that the plugin queued.
    pub fn run(&mut self, name: &str, snap: &Snapshot) -> Result<Vec<Action>, String> {
        let f: Function = {
            let st = self.state.borrow();
            let key = st
                .commands
                .iter()
                .find(|c| c.0 == name)
                .map(|c| &c.1)
                .ok_or(format!("no command `{name}`"))?;
            self.lua.registry_value(key).map_err(|e| e.to_string())?
        };
        self.begin(snap);
        let result = f.call::<()>(()).map_err(|e| e.to_string());
        let actions = std::mem::take(&mut self.state.borrow_mut().actions);
        result.map(|_| actions)
    }

    pub fn has_hook(&self, event: &str) -> bool {
        self.state.borrow().hooks.contains_key(event)
    }

    /// Run the hooks of an event. A hook that fails gives a notice.
    pub fn fire(&mut self, event: &str, snap: &Snapshot, arg: Option<&str>) -> Vec<Action> {
        let funcs: Vec<Function> = {
            let st = self.state.borrow();
            st.hooks
                .get(event)
                .into_iter()
                .flatten()
                .filter_map(|k| self.lua.registry_value(k).ok())
                .collect()
        };
        self.begin(snap);
        for f in funcs {
            if let Err(e) = f.call::<()>(arg.map(String::from)) {
                self.state
                    .borrow_mut()
                    .actions
                    .push(Action::Notify(format!("plugin error: {e}")));
            }
        }
        std::mem::take(&mut self.state.borrow_mut().actions)
    }

    fn begin(&self, snap: &Snapshot) {
        let mut st = self.state.borrow_mut();
        st.snap = snap.clone();
        st.actions.clear();
    }
}
