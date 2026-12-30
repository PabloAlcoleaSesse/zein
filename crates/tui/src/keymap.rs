//! The keymap file. `~/.config/zein/keymap.toml` binds keys to commands:
//!
//! ```toml
//! "ctrl+/" = "toggle_comment"
//! "f7" = "format"
//! "ctrl+shift+d" = "none"      # a key that does nothing
//! ```

use super::keys::{COMMANDS, Cmd};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{collections::HashMap, path::PathBuf};

/// A key, without the details that terminals disagree about.
type KeyId = (KeyCode, KeyModifiers);

#[derive(Default)]
pub(super) struct Keymap {
    /// `Some(None)` is a key that the user turned off.
    binds: HashMap<KeyId, Option<Cmd>>,
    labels: HashMap<usize, Vec<String>>,
}

/// The name of a command in the keymap file: `ToggleComment` is `toggle_comment`.
pub(super) fn command_id(cmd: Cmd) -> String {
    let name = format!("{cmd:?}");
    let mut id = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            id.push('_');
        }
        id.extend(c.to_lowercase());
    }
    id
}

fn command_named(id: &str) -> Option<Cmd> {
    COMMANDS.iter().map(|c| c.0).find(|&c| command_id(c) == id)
}

/// Make two spellings of one key the same: `Shift+D` and `D`, Shift+Tab and BackTab.
fn normal(code: KeyCode, mods: KeyModifiers) -> KeyId {
    let mut mods = mods & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT);
    let code = match code {
        KeyCode::BackTab => {
            mods |= KeyModifiers::SHIFT;
            KeyCode::Tab
        }
        KeyCode::Char(c) if c.is_alphabetic() => {
            if c.is_uppercase() {
                mods |= KeyModifiers::SHIFT;
            }
            KeyCode::Char(c.to_lowercase().next().unwrap_or(c))
        }
        // `?` is Shift+/ on some keyboards. The terminal already says which char it is.
        KeyCode::Char(c) => {
            mods -= KeyModifiers::SHIFT;
            KeyCode::Char(c)
        }
        other => other,
    };
    (code, mods)
}

/// Read `ctrl+shift+d`, `alt+up`, `f5` and so on.
pub(super) fn parse_key(text: &str) -> Result<KeyId, String> {
    let lower = text.trim().to_lowercase();
    let (mut parts, mut mods) = (lower.split('+').collect::<Vec<_>>(), KeyModifiers::NONE);
    // A key that is the `+` char: "ctrl++".
    let last = if lower.ends_with("++") || lower == "+" {
        parts.truncate(parts.len().saturating_sub(2));
        "+".to_string()
    } else {
        parts.pop().unwrap_or_default().to_string()
    };
    for m in parts {
        mods |= match m.trim() {
            "ctrl" | "control" => KeyModifiers::CONTROL,
            "alt" | "option" | "opt" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            "" => return Err(format!("`{text}` is not a key")),
            other => return Err(format!("unknown key part `{other}` (use ctrl, alt and shift)")),
        };
    }
    let code = match last.as_str() {
        "enter" | "return" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "space" => KeyCode::Char(' '),
        f if f.starts_with('f') && f.len() > 1 && f[1..].chars().all(|c| c.is_ascii_digit()) => match f[1..].parse::<u8>() {
            Ok(n @ 1..=12) => KeyCode::F(n),
            _ => return Err(format!("`{text}`: the F keys go from f1 to f12")),
        },
        c if c.chars().count() == 1 => KeyCode::Char(c.chars().next().unwrap_or(' ')),
        _ => return Err(format!("`{text}` is not a key")),
    };
    Ok(normal(code, mods))
}

/// Other chars that a terminal without the keyboard protocol sends for the same key.
fn aliases(key: KeyId) -> Vec<KeyId> {
    match key {
        (KeyCode::Char('/'), KeyModifiers::CONTROL) => vec![(KeyCode::Char('_'), KeyModifiers::CONTROL), (KeyCode::Char('7'), KeyModifiers::CONTROL)],
        (KeyCode::Char(']'), KeyModifiers::CONTROL) => vec![(KeyCode::Char('5'), KeyModifiers::CONTROL)],
        _ => vec![],
    }
}

/// How the palette shows a key: `Ctrl+Shift+D`.
fn show(key: KeyId) -> String {
    let (code, mods) = key;
    let mut s = String::new();
    for (m, name) in [(KeyModifiers::CONTROL, "Ctrl+"), (KeyModifiers::ALT, "Alt+"), (KeyModifiers::SHIFT, "Shift+")] {
        if mods.contains(m) {
            s += name;
        }
    }
    s += &match code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_uppercase().collect(),
        KeyCode::F(n) => format!("F{n}"),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        other => format!("{other:?}"),
    };
    s
}

/// A key that types text or moves the cursor cannot change without Ctrl or Alt. An F key and Shift+Tab are fine.
fn allowed(key: KeyId) -> bool {
    let (code, mods) = key;
    mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || matches!(code, KeyCode::F(_)) || (code, mods) == (KeyCode::Tab, KeyModifiers::SHIFT)
}

/// One line `"key" = "command"`. The key may hold an `=`.
fn pair(line: &str) -> Option<(String, String)> {
    let unquote = |s: &str| s.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')).map(String::from);
    let line = line.trim();
    let (key, rest) = if let Some(body) = line.strip_prefix('"') {
        let end = body.find('"')?;
        (body[..end].to_string(), body[end + 1..].trim().strip_prefix('=')?.to_string())
    } else {
        let (k, v) = line.split_once('=')?;
        (k.trim().to_string(), v.to_string())
    };
    let value = rest.split('#').next().unwrap_or("");
    Some((key, unquote(value)?))
}

impl super::App {
    /// The key that shows next to a command: the keys of the user, or the default key.
    pub(super) fn key_label(&self, cmd: Cmd) -> String {
        self.keymap.label(cmd).unwrap_or_else(|| COMMANDS.iter().find(|r| r.0 == cmd).map_or("", |r| r.2).to_string())
    }

    /// Open the keymap file. A new file starts with a short guide.
    pub(super) fn edit_keymap(&mut self) {
        let Some(path) = Keymap::path() else {
            self.msg = "Cannot find the settings folder.".into();
            return;
        };
        if !path.exists() && let Err(e) = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| super::session::write_private(&path, TEMPLATE)) {
            self.msg = format!("Cannot create the keymap file: {e}");
            return;
        }
        self.open_file(path);
        self.focus = super::Focus::Editor;
    }
}

impl Keymap {
    pub fn path() -> Option<PathBuf> {
        super::config::Config::path().map(|p| p.with_file_name("keymap.toml"))
    }

    /// Read the keymap file of the user. A missing file gives an empty keymap.
    pub fn load() -> (Keymap, Vec<String>) {
        match Self::path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Self::parse(&text),
            None => (Keymap::default(), vec![]),
        }
    }

    pub fn parse(text: &str) -> (Keymap, Vec<String>) {
        let (mut map, mut warns) = (Keymap::default(), vec![]);
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let n = i + 1;
            let Some((key, value)) = pair(line) else {
                warns.push(format!("keymap line {n}: expected \"key\" = \"command\""));
                continue;
            };
            let key = match parse_key(&key) {
                Ok(k) if allowed(k) => k,
                Ok(_) => {
                    warns.push(format!("keymap line {n}: `{key}` types text. Add ctrl or alt, or use an F key."));
                    continue;
                }
                Err(e) => {
                    warns.push(format!("keymap line {n}: {e}"));
                    continue;
                }
            };
            let cmd = if value == "none" {
                None
            } else if let Some(c) = command_named(&value) {
                Some(c)
            } else {
                warns.push(format!("keymap line {n}: unknown command `{value}` (see the command list in docs/CONFIG.md)"));
                continue;
            };
            for k in std::iter::once(key).chain(aliases(key)) {
                map.binds.insert(k, cmd);
            }
            if let Some(c) = cmd && let Some(at) = COMMANDS.iter().position(|r| r.0 == c) {
                map.labels.entry(at).or_default().push(show(key));
            }
        }
        (map, warns)
    }

    /// What the user decided for this key: `None` if the keymap says nothing about it.
    pub fn lookup(&self, k: &KeyEvent) -> Option<Option<Cmd>> {
        let (code, mods) = normal(k.code, k.modifiers);
        self.binds.get(&(code, mods)).copied()
    }

    /// The key that the palette shows for a command.
    pub fn label(&self, cmd: Cmd) -> Option<String> {
        let at = COMMANDS.iter().position(|r| r.0 == cmd)?;
        self.labels.get(&at).map(|keys| keys.join(" or "))
    }
}

pub(super) const TEMPLATE: &str = "# Keys for commands. One line for each key: \"ctrl+shift+d\" = \"command\".\n\
# A key needs ctrl or alt, or it is an F key. Use \"none\" to turn a key off.\n\
# The command names are in docs/CONFIG.md. Zein reads this file when it starts.\n\
#\n\
# \"ctrl+/\" = \"toggle_comment\"\n\
# \"f7\" = \"format\"\n\
# \"ctrl+shift+d\" = \"none\"\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn keys_are_read_from_text() {
        let ctrl = KeyModifiers::CONTROL;
        assert_eq!(parse_key("ctrl+s"), Ok((KeyCode::Char('s'), ctrl)));
        assert_eq!(parse_key("Ctrl+Shift+D"), Ok((KeyCode::Char('d'), ctrl | KeyModifiers::SHIFT)));
        assert_eq!(parse_key("alt+up"), Ok((KeyCode::Up, KeyModifiers::ALT)));
        assert_eq!(parse_key("F7"), Ok((KeyCode::F(7), KeyModifiers::NONE)));
        assert_eq!(parse_key("ctrl+space"), Ok((KeyCode::Char(' '), ctrl)));
        assert_eq!(parse_key("ctrl+/"), Ok((KeyCode::Char('/'), ctrl)));
        assert_eq!(parse_key("ctrl++"), Ok((KeyCode::Char('+'), ctrl)));
        assert_eq!(parse_key("option+pagedown"), Ok((KeyCode::PageDown, KeyModifiers::ALT)));
        assert_eq!(parse_key("shift+tab"), Ok((KeyCode::Tab, KeyModifiers::SHIFT)));
        assert!(parse_key("hyper+x").is_err());
        assert!(parse_key("ctrl+").is_err());
        assert!(parse_key("f13").is_err());
        assert!(parse_key("ctrl+banana").is_err());
    }

    #[test]
    fn the_spellings_of_one_key_match() {
        let (map, warns) = Keymap::parse("\"ctrl+shift+d\" = \"duplicate\"\n\"shift+tab\" = \"indent\"\n");
        assert!(warns.is_empty(), "{warns:?}");
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        assert_eq!(map.lookup(&key(KeyCode::Char('D'), ctrl_shift)), Some(Some(Cmd::Duplicate)));
        assert_eq!(map.lookup(&key(KeyCode::Char('d'), ctrl_shift)), Some(Some(Cmd::Duplicate)));
        assert_eq!(map.lookup(&key(KeyCode::Char('D'), KeyModifiers::CONTROL)), Some(Some(Cmd::Duplicate)), "an upper case letter means Shift");
        assert_eq!(map.lookup(&key(KeyCode::BackTab, KeyModifiers::NONE)), Some(Some(Cmd::Indent)));
        assert_eq!(map.lookup(&key(KeyCode::Char('d'), KeyModifiers::CONTROL)), None);
    }

    #[test]
    fn a_key_can_be_bound_turned_off_or_left_alone() {
        let text = "[keys]\n# a comment\n\"f7\" = \"format\"   # after\n\"ctrl+s\" = \"none\"\n\"ctrl+=\" = \"sidebar_wider\"\n";
        let (map, warns) = Keymap::parse(text);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(map.lookup(&key(KeyCode::F(7), KeyModifiers::NONE)), Some(Some(Cmd::Format)));
        assert_eq!(map.lookup(&key(KeyCode::Char('s'), KeyModifiers::CONTROL)), Some(None));
        assert_eq!(map.lookup(&key(KeyCode::Char('='), KeyModifiers::CONTROL)), Some(Some(Cmd::SidebarWider)));
        assert_eq!(map.lookup(&key(KeyCode::F(8), KeyModifiers::NONE)), None);
    }

    #[test]
    fn bad_lines_give_a_warning_and_the_rest_still_works() {
        let text = "\"ctrl+q\" = \"nope\"\n\"a\" = \"save\"\n\"ctrl+j\" = save\nhello\n\"ctrl+j\" = \"save\"\n\"foo+x\" = \"save\"\n";
        let (map, warns) = Keymap::parse(text);
        assert_eq!(warns.len(), 5, "{warns:?}");
        assert!(warns[0].starts_with("keymap line 1:") && warns[0].contains("unknown command `nope`"));
        assert!(warns[1].contains("types text"), "{}", warns[1]);
        assert_eq!(map.lookup(&key(KeyCode::Char('j'), KeyModifiers::CONTROL)), Some(Some(Cmd::Save)));
        assert_eq!(map.lookup(&key(KeyCode::Char('a'), KeyModifiers::NONE)), None, "a plain letter is never bound");
    }

    #[test]
    fn old_terminals_send_other_chars_for_ctrl_slash_and_ctrl_bracket() {
        let (map, _) = Keymap::parse("\"ctrl+/\" = \"find\"\n\"ctrl+]\" = \"goto_line\"\n");
        for c in ['/', '_', '7'] {
            assert_eq!(map.lookup(&key(KeyCode::Char(c), KeyModifiers::CONTROL)), Some(Some(Cmd::Find)), "{c}");
        }
        assert_eq!(map.lookup(&key(KeyCode::Char('5'), KeyModifiers::CONTROL)), Some(Some(Cmd::GotoLine)));
    }

    #[test]
    fn the_palette_shows_the_keys_of_the_user() {
        let (map, _) = Keymap::parse("\"ctrl+alt+f\" = \"format\"\n\"f10\" = \"format\"\n");
        assert_eq!(map.label(Cmd::Format).as_deref(), Some("Ctrl+Alt+F or F10"));
        assert_eq!(map.label(Cmd::Save), None);
    }

    #[test]
    fn every_command_has_a_unique_name() {
        let mut seen = std::collections::HashSet::new();
        for (cmd, ..) in COMMANDS {
            let id = command_id(*cmd);
            assert!(seen.insert(id.clone()), "{id} twice");
            assert_eq!(command_named(&id), Some(*cmd));
        }
        assert_eq!(command_id(Cmd::ToggleComment), "toggle_comment");
        assert_eq!(command_id(Cmd::Save), "save");
        assert!(seen.len() > 50);
    }

    #[test]
    fn the_template_has_no_active_line() {
        let (map, warns) = Keymap::parse(TEMPLATE);
        assert!(warns.is_empty() && map.binds.is_empty());
    }

    fn app_with(map: &str) -> crate::App {
        let mut app = crate::App::new(vec![], crate::config::Config::parse("").0);
        app.keymap = Keymap::parse(map).0;
        app
    }

    #[test]
    fn a_key_of_the_user_runs_its_command_and_the_default_stays() {
        let mut app = app_with("\"ctrl+j\" = \"goto_line\"\n");
        app.on_key(key(KeyCode::Char('j'), KeyModifiers::CONTROL));
        assert!(matches!(app.overlay, Some(crate::overlay::Overlay::Goto(_))));
        app.overlay = None;
        app.on_key(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert!(matches!(app.overlay, Some(crate::overlay::Overlay::Goto(_))), "Ctrl+G still works");
    }

    #[test]
    fn a_key_that_the_user_turned_off_does_nothing() {
        let mut app = app_with("\"ctrl+g\" = \"none\"\n");
        app.on_key(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert!(app.overlay.is_none());
    }

    #[test]
    fn the_palette_and_the_menus_show_the_key_of_the_user() {
        let app = app_with("\"ctrl+j\" = \"goto_line\"\n");
        assert_eq!(app.key_label(Cmd::GotoLine), "Ctrl+J");
        assert_eq!(app.key_label(Cmd::Save), "Ctrl+S");
        assert_eq!(app.key_label(Cmd::NewFolder), "");
    }
}
