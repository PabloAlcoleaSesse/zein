//! Bubble Tea owns the terminal. The editor and the UI exchange one event and one view at a time.
use super::{App, Focus, disk, keys::Cmd, probe};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use serde::Deserialize;
use std::{io::{self, BufRead, BufReader, Write}, os::{fd::IntoRawFd, unix::net::UnixStream}};

unsafe extern "C" {
    fn RunZein(fd: libc::c_int) -> libc::c_int;
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Event {
    kind: String,
    text: String,
    x: u16,
    y: u16,
    index: usize,
    delta: isize,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Event {
    fn key(&self) -> Option<KeyEvent> {
        let mut mods = KeyModifiers::NONE;
        mods.set(KeyModifiers::CONTROL, self.ctrl);
        mods.set(KeyModifiers::ALT, self.alt);
        mods.set(KeyModifiers::SHIFT, self.shift);
        let code = match self.text.as_str() {
            "enter" => KeyCode::Enter,
            "esc" => KeyCode::Esc,
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "tab" if self.shift => KeyCode::BackTab,
            "tab" => KeyCode::Tab,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pgup" => KeyCode::PageUp,
            "pgdown" => KeyCode::PageDown,
            "space" => KeyCode::Char(' '),
            s if s.chars().count() == 1 => KeyCode::Char(s.chars().next()?),
            s => KeyCode::F(s.strip_prefix('f')?.parse().ok()?),
        };
        Some(KeyEvent::new(code, mods))
    }

    fn apply(self, app: &mut App) {
        match self.kind.as_str() {
            "key" => if let Some(key) = self.key() { app.on_key(key); },
            "text" => for c in self.text.chars() {
                app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            },
            "paste" => app.paste(&self.text),
            "enhanced" => app.keyboard_enhanced = true,
            "focus" => app.check_on_focus(),
            "background" => if let Some(bg) = probe::parse_hex(&self.text) {
                app.terminal_bg = Some(bg);
                app.cfg.theme = app.cfg.theme.clone().tinted(Some(bg));
            },
            "choose" | "select" => app.choose_row(self.index, self.kind == "choose"),
            "tab" if self.index < app.docs.len() => {
                app.confirm = false;
                app.save_confirm = None;
                app.focus = Focus::Editor;
                app.select_tab(self.index);
            }
            "closetab" if self.index < app.docs.len() => {
                let armed = std::mem::take(&mut app.confirm) && app.active == self.index;
                app.select_tab(self.index);
                app.close_tab(self.index, armed);
            }
            "source" => app.source_click(&self.text, self.index),
            "settings" => app.run(Cmd::Settings, false),
            "read" => app.run(Cmd::Read, false),
            "context" => app.context_menu(self.x, self.y),
            "tabmenu" => app.tab_menu(self.index, self.x, self.y),
            "down" | "drag" | "up" => {
                let left = MouseButton::Left;
                let kind = match self.kind.as_str() {
                    "down" => MouseEventKind::Down(left),
                    "drag" => MouseEventKind::Drag(left),
                    _ => MouseEventKind::Up(left),
                };
                app.on_mouse(MouseEvent { kind, column: self.x, row: self.y, modifiers: KeyModifiers::NONE });
            }
            "scroll" => {
                if app.start.is_some() || app.overlay.is_some() {
                    let key = if self.delta > 0 { KeyCode::Down } else { KeyCode::Up };
                    app.on_key(KeyEvent::new(key, KeyModifiers::NONE));
                } else if app.side_area.contains(self.x, self.y) && app.source.side {
                    for _ in 0..self.delta.unsigned_abs() {
                        app.source_key(KeyEvent::new(if self.delta > 0 { KeyCode::Down } else { KeyCode::Up }, KeyModifiers::NONE));
                    }
                } else if app.side_area.contains(self.x, self.y) {
                    app.focus = Focus::Sidebar;
                    app.sel = app.sel.saturating_add_signed(self.delta).min(app.tree.len().saturating_sub(1));
                } else if let Some(i) = app.pane_rects.iter().position(|a| a.contains(self.x, self.y)) {
                    let p = &mut app.panes[i];
                    let d = &mut app.docs[p.doc];
                    let sy = if i == app.pane { &mut d.sy } else { &mut p.sy };
                    *sy = sy.saturating_add_signed(self.delta).min(d.buf.line_count().saturating_sub(app.edit_area.height.max(1) as usize));
                }
            }
            _ => {}
        }
    }
}

pub(super) fn run(app: &mut App) -> io::Result<()> {
    let (editor, ui) = UnixStream::pair()?;
    // SAFETY: Go takes sole ownership of this descriptor and closes it when the program exits.
    let thread = std::thread::spawn(move || unsafe { RunZein(ui.into_raw_fd()) });
    let result = serve(app, editor);
    let status = thread.join().map_err(|_| io::Error::other("Bubble Tea thread failed"))?;
    result?;
    if status != 0 { return Err(io::Error::other("Bubble Tea stopped with an error")); }
    Ok(())
}

fn parse_event(line: &str) -> Option<Event> {
    serde_json::from_str(line).ok()
}

fn serve(app: &mut App, editor: UnixStream) -> io::Result<()> {
    let mut stream = BufReader::new(editor);
    let mut size = (80, 24);
    let mut first = true;
    let mut line = String::new();
    loop {
        line.clear();
        if stream.read_line(&mut line)? == 0 { break; }
        // A line that is not an event is skipped. The editor must not stop because of it.
        let Some(event) = parse_event(&line) else { continue };
        if event.kind == "resize" { size = (event.x, event.y); }
        event.apply(app);
        if !first { app.tick(); }
        if app.quit {
            stream.get_mut().write_all(b"{\"quit\":true}\n")?;
            break;
        }
        let mut view = app.view(size.0, size.1);
        if first {
            let known = probe::answers(&std::env::var("TERM_PROGRAM").unwrap_or_default(), &std::env::var("TERM").unwrap_or_default());
            view["probe"] = (app.terminal_bg.is_none() && (known || std::env::var_os("ZEIN_PROBE").is_some())).into();
            view["wait"] = 1.into();
        } else if let Some(wait) = app.wait() {
            view["wait"] = (wait.as_millis().max(1) as u64).into();
        }
        if std::mem::take(&mut app.copy) { view["copy"] = app.clip.clone().into(); }
        if let Some(run) = app.run_request.take() {
            let env: Vec<String> = run.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let dir = run.dir.map(|d| d.display().to_string()).unwrap_or_default();
            view["run"] = serde_json::json!({"program":run.program,"args":run.args,"pause":run.pause,"embed":run.embed,"env":env,"dir":dir});
        }
        let mut bytes = serde_json::to_vec(&view)?;
        bytes.push(b'\n');
        stream.get_mut().write_all(&bytes)?;
        if first {
            first = false;
            app.disk = Some(disk::Worker::start(&app.root));
            app.disk_pending += 1;
            app.load_plugins();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_line_is_not_an_event() {
        assert!(parse_event("not json").is_none());
        assert!(parse_event("{\"Kind\": 5}").is_none());
        assert!(parse_event("").is_none());
        assert_eq!(parse_event("{\"Kind\":\"focus\"}").map(|e| e.kind), Some("focus".to_string()));
    }
}
