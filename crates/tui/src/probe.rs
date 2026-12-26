//! The background colour of the terminal. The `terminal` theme uses it to make the sidebar and
//! the bars a little darker than the editor, and so keep the look of the terminal.

pub(super) type Rgb = (u8, u8, u8);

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

/// Darker than the bars: the sidebar is its own section.
pub(super) fn sidebar(bg: Rgb) -> Rgb {
    scale(bg, if is_dark(bg) { 0.66 } else { 0.91 })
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

/// True if this terminal is known to answer the question. Others would not answer, and the wait is lost.
pub(super) fn answers(program: &str, term: &str) -> bool {
    matches!(program, "iTerm.app" | "WezTerm" | "ghostty" | "vscode" | "rio" | "Hyper")
        || matches!(term, "xterm-kitty" | "xterm-ghostty" | "alacritty" | "foot" | "wezterm" | "contour")
}

#[cfg(test)]
mod tests {
    use super::*;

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
