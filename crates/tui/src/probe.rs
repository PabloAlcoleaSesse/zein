//! The background colour of the terminal. The `terminal` theme uses it to make the sidebar and
//! the bars a little darker than the editor, and so keep the look of the terminal.

pub(super) type Rgb = (u8, u8, u8);

/// Read the answer to the `OSC 11` question: `ESC ] 11 ; rgb:RRRR/GGGG/BBBB` and a terminator.
pub(super) fn parse_reply(bytes: &[u8]) -> Option<Rgb> {
    let text = String::from_utf8_lossy(bytes);
    let rest = &text[text.find("rgb:")? + 4..];
    let mut parts = rest.split('/');
    let mut channel = |last: bool| -> Option<u8> {
        let part = parts.next()?;
        let digits: String = part.chars().take_while(char::is_ascii_hexdigit).collect();
        let digits = if last { &digits[..digits.len().min(4)] } else { &digits[..] };
        let value = u32::from_str_radix(digits, 16).ok()?;
        // One to four hex digits: scale the value to 8 bits.
        let max = 16u32.pow(digits.len() as u32) - 1;
        Some((value * 255 / max) as u8)
    };
    Some((channel(false)?, channel(false)?, channel(true)?))
}

/// `#rrggbb` or `rrggbb`.
pub(super) fn parse_hex(text: &str) -> Option<Rgb> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(t, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub(super) fn is_dark((r, g, b): Rgb) -> bool {
    (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 < 128
}

/// A little darker than `bg`: the sidebar and the bars.
pub(super) fn chrome(bg: Rgb) -> Rgb {
    scale(bg, if is_dark(bg) { 0.78 } else { 0.95 })
}

/// A little different from `bg`: the line of the cursor.
pub(super) fn line(bg: Rgb) -> Rgb {
    if is_dark(bg) { lift(bg, 12) } else { scale(bg, 0.96) }
}

fn scale((r, g, b): Rgb, k: f32) -> Rgb {
    let f = |c: u8| (c as f32 * k).round().clamp(0.0, 255.0) as u8;
    (f(r), f(g), f(b))
}

fn lift((r, g, b): Rgb, by: u8) -> Rgb {
    (r.saturating_add(by), g.saturating_add(by), b.saturating_add(by))
}

use std::sync::OnceLock;

static ANSWER: OnceLock<Option<Rgb>> = OnceLock::new();

/// The answer of an earlier `background()` call. It does not ask.
pub(super) fn cached() -> Option<Rgb> {
    ANSWER.get().copied().flatten()
}

/// True if this terminal is known to answer the question. Others would not answer, and the wait is lost.
fn answers(program: &str, term: &str) -> bool {
    matches!(program, "iTerm.app" | "WezTerm" | "ghostty" | "vscode" | "rio" | "Hyper")
        || matches!(term, "xterm-kitty" | "xterm-ghostty" | "alacritty" | "foot" | "wezterm" | "contour")
}

/// The background colour of the terminal. The first call asks the terminal, and waits at most 60 ms.
/// `ZEIN_BG=#rrggbb` gives the colour without a question, and `ZEIN_PROBE=1` asks on any terminal.
pub(super) fn background() -> Option<Rgb> {
    *ANSWER.get_or_init(|| {
        if let Ok(v) = std::env::var("ZEIN_BG") {
            return parse_hex(&v);
        }
        let known = answers(&std::env::var("TERM_PROGRAM").unwrap_or_default(), &std::env::var("TERM").unwrap_or_default());
        if known || std::env::var_os("ZEIN_PROBE").is_some() { ask() } else { None }
    })
}

#[cfg(unix)]
fn ask() -> Option<Rgb> {
    use std::io::Write;
    // SAFETY: `isatty` and `poll` only read the descriptors that we pass.
    unsafe {
        if libc::isatty(0) == 0 || libc::isatty(1) == 0 {
            return None;
        }
    }
    let mut out = std::io::stdout();
    out.write_all(b"\x1b]11;?\x1b\\").ok()?;
    out.flush().ok()?;
    let mut buf = [0u8; 64];
    let mut got = 0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60);
    while got < buf.len() {
        let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
        let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        // SAFETY: `fd` is one valid `pollfd`, and `buf[got..]` has room for the bytes that we ask for.
        let ready = unsafe { libc::poll(&mut fd, 1, left) };
        if ready <= 0 {
            break;
        }
        let n = unsafe { libc::read(0, buf[got..].as_mut_ptr().cast(), buf.len() - got) };
        if n <= 0 {
            break;
        }
        got += n as usize;
        // The answer ends with BEL or ESC \.
        if buf[..got].contains(&7) || buf[..got].windows(2).any(|w| w == b"\x1b\\") {
            break;
        }
    }
    parse_reply(&buf[..got])
}

#[cfg(not(unix))]
fn ask() -> Option<Rgb> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_of_the_terminal_is_read() {
        assert_eq!(parse_reply(b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\"), Some((30, 30, 46)));
        assert_eq!(parse_reply(b"\x1b]11;rgb:ff/00/80\x07"), Some((255, 0, 128)));
        assert_eq!(parse_reply(b"\x1b]11;rgb:f/0/8\x07"), Some((255, 0, 136)));
        assert_eq!(parse_reply(b"x"), None);
        assert_eq!(parse_reply(b""), None);
    }

    #[test]
    fn only_known_terminals_are_asked() {
        assert!(answers("iTerm.app", "xterm-256color"));
        assert!(answers("", "xterm-kitty"));
        assert!(!answers("Apple_Terminal", "xterm-256color"));
        assert!(!answers("", "screen"));
    }

    #[test]
    fn a_hex_colour_is_read() {
        assert_eq!(parse_hex("#1e1e2e"), Some((30, 30, 46)));
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(parse_hex("123"), None);
    }

    #[test]
    fn the_chrome_is_darker_than_a_dark_background_and_a_light_one() {
        let dark = (30, 30, 46);
        let c = chrome(dark);
        assert!(c.0 < dark.0 && c.2 < dark.2);
        let light = (250, 250, 250);
        assert!(chrome(light).0 < 250);
        assert!(line(dark).0 > dark.0);
        assert!(line(light).0 < 250);
    }
}
