//! The config file and the themes.
//!
//! The file is `$XDG_CONFIG_HOME/zein/config.toml`, or `~/.config/zein/config.toml`.
//! It uses a small part of TOML: `key = value` lines, `[section]` headers and `#` comments.
//! A value is a string, an integer, `true`, `false` or a list of strings.

use serde::Serialize;
use std::{collections::HashMap, path::PathBuf};
use zein_syntax::Class;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(untagged)]
pub enum Color {
    #[default]
    Reset,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Theme {
    pub name: &'static str,
    pub gutter: Color,
    pub selection: Color,
    pub accent: Color,
    pub popup_bg: Color,
    pub bar_bg: Color,
    /// The background of the editor and of the sidebar. `Reset` keeps the terminal background.
    pub bg: Color,
    pub fg: Color,
    pub side_bg: Color,
    pub tab_active_fg: Color,
    pub tab_active_bg: Color,
    pub status_fg: Color,
    pub status_bg: Color,
    /// The background of the line with the cursor. `Reset` means no highlight.
    pub line: Color,
    pub dir: Color,
    pub error: Color,
    pub warning: Color,
    pub git_added: Color,
    pub git_modified: Color,
    pub git_deleted: Color,
    #[serde(skip)]
    syntax: HashMap<Class, Color>,
}

const CLASSES: &[(&str, Class)] = &[
    ("keyword", Class::Keyword),
    ("string", Class::String),
    ("escape", Class::Escape),
    ("comment", Class::Comment),
    ("function", Class::Function),
    ("method", Class::Method),
    ("type", Class::Type),
    ("module", Class::Module),
    ("number", Class::Number),
    ("constant", Class::Constant),
    ("operator", Class::Operator),
    ("punctuation", Class::Punctuation),
    ("variable", Class::Variable),
    ("property", Class::Property),
    ("attribute", Class::Attribute),
    ("tag", Class::Tag),
    ("heading", Class::Heading),
    ("link", Class::Link),
];

fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Theme {
    pub fn by_name(name: &str) -> Option<Theme> {
        match name {
            "terminal" => Some(Self::terminal()),
            "zein-dark" => Some(Self::dark()),
            "zein-light" => Some(Self::light()),
            "mono" => Some(Self::mono()),
            _ => None,
        }
    }

    const NAMES: [&'static str; 4] = ["terminal", "zein-dark", "zein-light", "mono"];

    /// For the themes that use the colours of the terminal: make the sidebar and the bars a little
    /// darker than the background of the terminal, and tint the line of the cursor. Other themes stay.
    pub fn tinted(mut self, background: Option<(u8, u8, u8)>) -> Theme {
        use super::probe;
        let Some(bg) = background.filter(|_| matches!(self.name, "terminal" | "mono")) else { return self };
        let color = |(r, g, b)| Color::Rgb(r, g, b);
        let chrome = color(probe::chrome(bg));
        (self.side_bg, self.bar_bg, self.status_bg) = (color(probe::sidebar(bg)), chrome, chrome);
        self.line = color(probe::line(bg));
        // The active tab joins the editor: it keeps the background of the terminal.
        (self.tab_active_bg, self.tab_active_fg) = (Color::Reset, self.accent);
        self
    }

    /// The theme after this one in the list.
    pub fn next(&self) -> Theme {
        let i = Self::NAMES.iter().position(|n| *n == self.name).unwrap_or(0);
        Self::by_name(Self::NAMES[(i + 1) % Self::NAMES.len()]).unwrap_or_else(Self::terminal)
    }

    pub fn syntax(&self, class: Class) -> Option<Color> {
        self.syntax.get(&class).copied()
    }

    /// Change one colour by its name in the config file. It returns false if the name is not known.
    fn set(&mut self, key: &str, c: Color) -> bool {
        if let Some(&(_, class)) = CLASSES.iter().find(|(n, _)| *n == key) {
            self.syntax.insert(class, c);
            return true;
        }
        let slot = match key {
            "gutter" => &mut self.gutter,
            "selection" => &mut self.selection,
            "accent" => &mut self.accent,
            "popup_bg" => &mut self.popup_bg,
            "bar_bg" => &mut self.bar_bg,
            "tab_active_fg" => &mut self.tab_active_fg,
            "tab_active_bg" => &mut self.tab_active_bg,
            "status_fg" => &mut self.status_fg,
            "status_bg" => &mut self.status_bg,
            "bg" => &mut self.bg,
            "fg" => &mut self.fg,
            "side_bg" => &mut self.side_bg,
            "line" => &mut self.line,
            "dir" => &mut self.dir,
            "error" => &mut self.error,
            "warning" => &mut self.warning,
            "git_added" => &mut self.git_added,
            "git_modified" => &mut self.git_modified,
            "git_deleted" => &mut self.git_deleted,
            _ => return false,
        };
        *slot = c;
        true
    }

    /// Only the 16 colours of the terminal palette. The theme of the terminal shows through.
    fn terminal() -> Theme {
        let syntax = [
            (Class::Keyword, Color::Indexed(5)),
            (Class::String, Color::Indexed(2)),
            (Class::Escape, Color::Indexed(6)),
            (Class::Comment, Color::Indexed(8)),
            (Class::Function, Color::Indexed(4)),
            (Class::Method, Color::Indexed(12)),
            (Class::Module, Color::Indexed(14)),
            (Class::Type, Color::Indexed(3)),
            (Class::Number, Color::Indexed(3)),
            (Class::Constant, Color::Indexed(3)),
            (Class::Operator, Color::Indexed(6)),
            (Class::Property, Color::Indexed(1)),
            (Class::Attribute, Color::Indexed(3)),
            (Class::Tag, Color::Indexed(1)),
            (Class::Heading, Color::Indexed(1)),
            (Class::Link, Color::Indexed(4)),
        ];
        Theme {
            name: "terminal",
            gutter: Color::Indexed(8),
            selection: Color::Indexed(8),
            accent: Color::Indexed(6),
            popup_bg: Color::Reset,
            bar_bg: Color::Reset,
            bg: Color::Reset,
            fg: Color::Reset,
            side_bg: Color::Reset,
            tab_active_fg: Color::Indexed(0),
            tab_active_bg: Color::Indexed(6),
            status_fg: Color::Reset,
            status_bg: Color::Reset,
            line: Color::Reset,
            dir: Color::Indexed(4),
            error: Color::Indexed(1),
            warning: Color::Indexed(3),
            git_added: Color::Indexed(2),
            git_modified: Color::Indexed(3),
            git_deleted: Color::Indexed(1),
            syntax: syntax.into_iter().collect(),
        }
    }

    fn dark() -> Theme {
        let syntax = [
            (Class::Keyword, 0xc678dd),
            (Class::String, 0x98c379),
            (Class::Escape, 0x56b6c2),
            (Class::Comment, 0x7f848e),
            (Class::Function, 0x61afef),
            (Class::Method, 0x4fb4d8),
            (Class::Module, 0x4ec9b0),
            (Class::Type, 0xe5c07b),
            (Class::Number, 0xd19a66),
            (Class::Constant, 0xd19a66),
            (Class::Operator, 0x56b6c2),
            (Class::Property, 0xe06c75),
            (Class::Attribute, 0xe5c07b),
            (Class::Tag, 0xe06c75),
            (Class::Heading, 0xe06c75),
            (Class::Link, 0x61afef),
        ];
        Theme {
            name: "zein-dark",
            gutter: rgb(0x5c6370),
            selection: rgb(0x3e4451),
            accent: rgb(0x56b6c2),
            popup_bg: rgb(0x2c313a),
            bar_bg: rgb(0x21252b),
            bg: rgb(0x282c34),
            fg: rgb(0xabb2bf),
            side_bg: rgb(0x1b1f24),
            tab_active_fg: rgb(0xe6e9ef),
            tab_active_bg: rgb(0x282c34),
            status_fg: rgb(0xabb2bf),
            status_bg: rgb(0x21252b),
            line: rgb(0x2c313a),
            dir: rgb(0x61afef),
            error: rgb(0xe06c75),
            warning: rgb(0xe5c07b),
            git_added: rgb(0x98c379),
            git_modified: rgb(0xe5c07b),
            git_deleted: rgb(0xe06c75),
            syntax: syntax.into_iter().map(|(c, h)| (c, rgb(h))).collect(),
        }
    }

    fn light() -> Theme {
        let syntax = [
            (Class::Keyword, 0xa626a4),
            (Class::String, 0x50a14f),
            (Class::Escape, 0x0184bc),
            (Class::Comment, 0x8a8f99),
            (Class::Function, 0x4078f2),
            (Class::Method, 0x0a7aa5),
            (Class::Module, 0x0e8a73),
            (Class::Type, 0xb76b01),
            (Class::Number, 0x986801),
            (Class::Constant, 0x986801),
            (Class::Operator, 0x0184bc),
            (Class::Property, 0xe45649),
            (Class::Attribute, 0xb76b01),
            (Class::Tag, 0xe45649),
            (Class::Heading, 0xe45649),
            (Class::Link, 0x4078f2),
        ];
        Theme {
            name: "zein-light",
            gutter: rgb(0x9d9d9f),
            selection: rgb(0xd0d8f0),
            accent: rgb(0x4078f2),
            popup_bg: rgb(0xeff0f1),
            bar_bg: rgb(0xe9e9ea),
            bg: rgb(0xfafafa),
            fg: rgb(0x383a42),
            side_bg: rgb(0xf0f0f1),
            tab_active_fg: rgb(0x383a42),
            tab_active_bg: rgb(0xfafafa),
            status_fg: rgb(0x383a42),
            status_bg: rgb(0xe9e9ea),
            line: rgb(0xefefef),
            dir: rgb(0x4078f2),
            error: rgb(0xe45649),
            warning: rgb(0xb76b01),
            git_added: rgb(0x50a14f),
            git_modified: rgb(0xb76b01),
            git_deleted: rgb(0xe45649),
            syntax: syntax.into_iter().map(|(c, h)| (c, rgb(h))).collect(),
        }
    }

    /// No syntax colours. The terminal keeps its own colours.
    fn mono() -> Theme {
        Theme {
            name: "mono",
            syntax: HashMap::new(),
            ..Self::terminal()
        }
    }
}

pub struct Config {
    pub tab_size: usize,
    pub use_tabs: bool,
    pub sidebar: bool,
    pub sidebar_right: bool,
    /// Nerd Font icons in the sidebar and the top bar.
    pub icons: bool,
    /// A rounded frame around the sidebar and the editor.
    pub frame: bool,
    /// The name in the greeting of the start menu.
    pub name: Option<String>,
    pub sidebar_width: u16,
    pub auto_pairs: bool,
    pub theme: Theme,
    /// Language name to the command line of its language server.
    pub lsp: HashMap<String, Vec<String>>,
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(dir()?.join("zein").join("config.toml"))
    }

    /// The folder of the Lua plugins.
    pub fn plugins_dir() -> Option<PathBuf> {
        Some(dir()?.join("zein").join("plugins"))
    }

    /// Load the config file. A missing file gives the defaults. Bad lines give warnings.
    pub fn load() -> (Config, Vec<String>) {
        match Self::path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Self::parse(&text),
            None => Self::parse(""),
        }
    }

    pub fn indent_unit(&self) -> String {
        if self.use_tabs { "\t".into() } else { " ".repeat(self.tab_size) }
    }

    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut c = Config {
            tab_size: 4,
            use_tabs: false,
            sidebar: true,
            sidebar_right: false,
            icons: true,
            frame: false,
            name: None,
            sidebar_width: 28,
            auto_pairs: true,
            theme: Theme::terminal(),
            lsp: HashMap::new(),
        };
        let mut warns = vec![];
        let mut section = String::new();
        for (i, raw) in text.lines().enumerate() {
            let n = i + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_string();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                warns.push(format!("config line {n}: expected key = value"));
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let result = match section.as_str() {
                "" => c.set_top(key, value),
                "colors" => match parse_color(value) {
                    Some(color) if c.theme.set(key, color) => Ok(()),
                    Some(_) => Err(format!("unknown colour `{key}`")),
                    None => Err("a colour looks like \"#rrggbb\"".to_string()),
                },
                s if s.starts_with("lsp.") => c.set_lsp(&s[4..], key, value),
                s => Err(format!("unknown section `{s}`")),
            };
            if let Err(e) = result {
                warns.push(format!("config line {n}: {e}"));
            }
        }
        (c, warns)
    }

    fn set_top(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "tab_size" => match value.parse::<usize>() {
                Ok(n @ 1..=16) => self.tab_size = n,
                _ => return Err("tab_size is a number from 1 to 16".into()),
            },
            "use_tabs" => self.use_tabs = parse_bool(value)?,
            "sidebar" => self.sidebar = parse_bool(value)?,
            "icons" => self.icons = parse_bool(value)?,
            "frame" => self.frame = parse_bool(value)?,
            "name" => self.name = Some(parse_string(value).ok_or("name is a string")?),
            "sidebar_side" => match parse_string(value).as_deref() {
                Some("left") => self.sidebar_right = false,
                Some("right") => self.sidebar_right = true,
                _ => return Err("sidebar_side is \"left\" or \"right\"".into()),
            },
            "sidebar_width" => match value.parse::<u16>() {
                Ok(n @ 10..=80) => self.sidebar_width = n,
                _ => return Err("sidebar_width is a number from 10 to 80".into()),
            },
            "auto_pairs" => self.auto_pairs = parse_bool(value)?,
            "theme" => {
                let name = parse_string(value).ok_or("a theme name is a string")?;
                self.theme = Theme::by_name(&name).ok_or(format!("unknown theme `{name}` (terminal, zein-dark, zein-light, mono)"))?;
            }
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }

    fn set_lsp(&mut self, lang: &str, key: &str, value: &str) -> Result<(), String> {
        let entry = self.lsp.entry(lang.to_string()).or_default();
        match key {
            "command" => {
                let cmd = parse_string(value).ok_or("command is a string")?;
                entry.insert(0, cmd);
            }
            "args" => {
                let args = parse_list(value).ok_or("args is a list of strings")?;
                entry.extend(args);
            }
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

fn dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// Remove a `#` comment. A `#` inside a string stays.
fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err("expected true or false".into()),
    }
}

fn parse_string(v: &str) -> Option<String> {
    v.strip_prefix('"')?.strip_suffix('"').map(String::from)
}

fn parse_list(v: &str) -> Option<Vec<String>> {
    let inner = v.strip_prefix('[')?.strip_suffix(']')?;
    inner.split(',').map(str::trim).filter(|s| !s.is_empty()).map(parse_string).collect()
}

fn parse_color(v: &str) -> Option<Color> {
    let hex = parse_string(v)?;
    let hex = hex.strip_prefix('#').filter(|h| h.len() == 6)?;
    u32::from_str_radix(hex, 16).ok().map(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_coloured_themes_colour_methods_and_libraries() {
        for name in ["terminal", "zein-dark", "zein-light"] {
            let t = Theme::by_name(name).unwrap();
            for class in [Class::Method, Class::Module] {
                assert!(t.syntax(class).is_some(), "{name} has no colour for {class:?}");
            }
        }
        assert!(Theme::by_name("mono").unwrap().syntax(Class::Method).is_none());
        let (c, w) = Config::parse("[colors]\nmethod = \"#112233\"\nmodule = \"#445566\"\n");
        assert!(w.is_empty(), "{w:?}");
        assert!(c.theme.syntax(Class::Method) == Some(rgb(0x112233)) && c.theme.syntax(Class::Module) == Some(rgb(0x445566)));
    }

    #[test]
    fn defaults() {
        let (c, w) = Config::parse("");
        assert_eq!(c.tab_size, 4);
        assert!(!c.use_tabs && c.sidebar && c.auto_pairs);
        assert_eq!(c.indent_unit(), "    ");
        assert_eq!(c.theme.name, "terminal");
        assert!(w.is_empty());
    }

    #[test]
    fn reads_values_and_comments() {
        let (c, w) = Config::parse("# top\ntab_size = 2\nuse_tabs = true # tabs\nsidebar=false\ntheme = \"zein-light\"\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.tab_size, 2);
        assert_eq!(c.indent_unit(), "\t");
        assert!(!c.sidebar);
        assert_eq!(c.theme.name, "zein-light");
    }

    #[test]
    fn colors_override_the_theme() {
        let (c, w) = Config::parse("[colors]\nkeyword = \"#ff0000\" # red\nselection = \"#010203\"\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.theme.syntax(Class::Keyword), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(c.theme.selection, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn language_server_command() {
        let (c, w) = Config::parse("[lsp.rust]\ncommand = \"ra\"\nargs = [\"--a\", \"b\"]\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.lsp["rust"], vec!["ra", "--a", "b"]);
    }

    #[test]
    fn bad_lines_give_a_warning_with_the_line_number_and_keep_defaults() {
        let (c, w) = Config::parse("tab_size = x\nnope = 1\n[colors]\nkeyword = \"red\"\nfoo bar\ntheme = \"nope\"\n");
        assert_eq!(w.len(), 5, "{w:?}");
        for (i, line) in [1, 2, 4, 5, 6].iter().enumerate() {
            assert!(w[i].contains(&format!("line {line}")), "{w:?}");
        }
        assert_eq!(c.tab_size, 4);
        assert_eq!(c.theme.name, "terminal");
    }

    #[test]
    fn tab_size_has_limits() {
        assert_eq!(Config::parse("tab_size = 0").1.len(), 1);
        assert_eq!(Config::parse("tab_size = 100").1.len(), 1);
        assert_eq!(Config::parse("tab_size = 8").0.tab_size, 8);
    }

    #[test]
    fn the_name_for_the_greeting() {
        assert_eq!(Config::parse("").0.name, None);
        assert_eq!(Config::parse("name = \"Ana\"").0.name.as_deref(), Some("Ana"));
        assert_eq!(Config::parse("name = 5").1.len(), 1);
    }

    #[test]
    fn the_frame_is_off_until_the_config_turns_it_on() {
        assert!(!Config::parse("").0.frame);
        assert!(Config::parse("frame = true").0.frame);
        assert_eq!(Config::parse("frame = 3").1.len(), 1);
    }

    #[test]
    fn sidebar_side_and_width() {
        let (c, w) = Config::parse("");
        assert!(!c.sidebar_right && c.sidebar_width == 28 && w.is_empty());
        let (c, w) = Config::parse("sidebar_side = \"right\"\nsidebar_width = 40\n");
        assert!(c.sidebar_right && c.sidebar_width == 40 && w.is_empty(), "{w:?}");
        assert!(!Config::parse("sidebar_side = \"left\"").0.sidebar_right);
        assert_eq!(Config::parse("sidebar_side = \"top\"").1.len(), 1);
        assert_eq!(Config::parse("sidebar_width = 5").1.len(), 1);
        assert_eq!(Config::parse("sidebar_width = 200").1.len(), 1);
    }

    #[test]
    fn the_default_theme_uses_only_the_colours_of_the_terminal() {
        let (c, _) = Config::parse("");
        assert_eq!(c.theme.name, "terminal");
        let t = &c.theme;
        let slots = [t.gutter, t.selection, t.accent, t.popup_bg, t.bar_bg, t.bg, t.fg, t.side_bg, t.tab_active_fg, t.tab_active_bg, t.status_fg, t.status_bg, t.line, t.dir, t.error, t.warning, t.git_added, t.git_modified, t.git_deleted];
        let classes = CLASSES.iter().filter_map(|(_, class)| t.syntax(*class));
        assert!(slots.into_iter().chain(classes).all(|c| !matches!(c, Color::Rgb(..) | Color::Indexed(16..))));
        assert!(t.syntax(Class::Keyword).is_some());
    }

    #[test]
    fn the_switch_theme_command_goes_through_all_themes() {
        let mut t = Theme::by_name("terminal").unwrap();
        let mut seen = vec![t.name];
        for _ in 0..4 {
            t = t.next();
            seen.push(t.name);
        }
        assert_eq!(seen, ["terminal", "zein-dark", "zein-light", "mono", "terminal"]);
    }

    #[test]
    fn mono_theme_has_no_syntax_colors() {
        let (c, _) = Config::parse("theme = \"mono\"");
        assert_eq!(c.theme.syntax(Class::Keyword), None);
    }
}
