//! The config file and the themes.
//!
//! The file is `$XDG_CONFIG_HOME/zein/config.toml`, or `~/.config/zein/config.toml`.
//! It uses a small part of TOML: `key = value` lines, `[section]` headers and `#` comments.
//! A value is a string, an integer, `true`, `false` or a list of strings.

use serde::Serialize;
use std::{collections::HashMap, path::{Path, PathBuf}};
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
    /// Open the completion list while typing.
    pub auto_complete: bool,
    /// Lines that stay visible above and below the cursor when the view scrolls.
    pub scroll_margin: usize,
    pub trim_trailing_whitespace: bool,
    pub final_newline: bool,
    /// Ask the language server to format the file before each save.
    pub format_on_save: bool,
    /// Save a changed file after this many seconds without an edit. 0 means never.
    pub autosave_delay: u64,
    pub line_numbers: bool,
    /// Give the line of the cursor its own background.
    pub highlight_line: bool,
    /// Long lines continue on the next screen rows.
    pub soft_wrap: bool,
    /// The `terminal` theme makes the sidebar and the bars a little darker than the terminal.
    pub tint_chrome: bool,
    /// Show who changed the line of the cursor in the status bar.
    pub show_blame: bool,
    /// Show the files and folders whose name starts with a dot.
    pub show_hidden: bool,
    /// Seconds between two looks at the file on disk.
    pub reload_interval: u64,
    pub theme: Theme,
    /// Language name to the command line of its language server.
    pub lsp: HashMap<String, super::lsp::User>,
    /// Indentation of one language: `[language.python]`.
    pub languages: HashMap<String, LangIndent>,
}

/// The settings that one language can change.
#[derive(Default, Clone, Copy)]
pub struct LangIndent {
    pub tab_size: Option<usize>,
    pub use_tabs: Option<bool>,
}

pub enum Kind {
    Bool,
    Number { min: i64, max: i64, step: i64 },
    Choice(&'static [&'static str]),
}

/// A setting that the Settings dialog shows.
pub struct Spec {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: Kind,
    /// One line. The dialog shows it under the list.
    pub help: &'static str,
}

const THEMES: &[&str] = &["terminal", "zein-dark", "zein-light", "mono"];

pub const SETTINGS: &[Spec] = &[
    Spec { key: "tab_size", label: "Tab size", group: "Editor", kind: Kind::Number { min: 1, max: 16, step: 1 }, help: "Columns for one indent, and for one tab character." },
    Spec { key: "use_tabs", label: "Indent with tabs", group: "Editor", kind: Kind::Bool, help: "Off: indent with spaces." },
    Spec { key: "auto_pairs", label: "Auto pairs", group: "Editor", kind: Kind::Bool, help: "Type ( and get the closing ) too." },
    Spec { key: "auto_complete", label: "Complete while typing", group: "Editor", kind: Kind::Bool, help: "Open the completion list as you type. Ctrl+Space always works." },
    Spec { key: "scroll_margin", label: "Scroll margin", group: "Editor", kind: Kind::Number { min: 0, max: 20, step: 1 }, help: "Lines kept above and below the cursor when the view scrolls." },
    Spec { key: "trim_trailing_whitespace", label: "Trim spaces at line ends", group: "Editor", kind: Kind::Bool, help: "Remove spaces at the end of each line when you save." },
    Spec { key: "final_newline", label: "Final newline", group: "Editor", kind: Kind::Bool, help: "End the file with a line break when you save." },
    Spec { key: "format_on_save", label: "Format on save", group: "Editor", kind: Kind::Bool, help: "Ask the language server to format the file when you save. Autosave does not format." },
    Spec { key: "autosave_delay", label: "Autosave after (seconds)", group: "Editor", kind: Kind::Number { min: 0, max: 600, step: 5 }, help: "Save a changed file after this long without typing. 0 is off." },
    Spec { key: "line_numbers", label: "Line numbers", group: "View", kind: Kind::Bool, help: "Show the number of each line." },
    Spec { key: "highlight_line", label: "Highlight the current line", group: "View", kind: Kind::Bool, help: "Give the line of the cursor its own background." },
    Spec { key: "soft_wrap", label: "Soft wrap", group: "View", kind: Kind::Bool, help: "Long lines continue on the next screen rows. Also in the palette." },
    Spec { key: "show_blame", label: "Git blame in the status bar", group: "View", kind: Kind::Bool, help: "Show who changed the line of the cursor, when, and why." },
    Spec { key: "theme", label: "Theme", group: "View", kind: Kind::Choice(THEMES), help: "Colors set in [colors] of the config file stay for the next start only." },
    Spec { key: "tint_chrome", label: "Tint the sidebar and the bars", group: "View", kind: Kind::Bool, help: "Terminal theme: make the sidebar and the bars darker than the terminal. Off: they keep the background of the terminal." },
    Spec { key: "icons", label: "Icons", group: "View", kind: Kind::Bool, help: "Nerd Font icons in the sidebar and the top bar." },
    Spec { key: "frame", label: "Frame", group: "View", kind: Kind::Bool, help: "A rounded frame around the sidebar and the editor." },
    Spec { key: "sidebar", label: "Sidebar", group: "View", kind: Kind::Bool, help: "Show the files at the start. Ctrl+B shows or hides it." },
    Spec { key: "sidebar_side", label: "Sidebar side", group: "View", kind: Kind::Choice(&["left", "right"]), help: "Put the files on the left or on the right." },
    Spec { key: "sidebar_width", label: "Sidebar width", group: "View", kind: Kind::Number { min: 10, max: 80, step: 2 }, help: "Columns of the sidebar. You can also drag its border." },
    Spec { key: "show_hidden", label: "Show hidden files", group: "Files", kind: Kind::Bool, help: "Show names that start with a dot (but not .git)." },
    Spec { key: "reload_interval", label: "Look at the disk every (seconds)", group: "Files", kind: Kind::Number { min: 1, max: 60, step: 1 }, help: "How often a file that you did not change is read again." },
];

impl Config {
    /// Apply the tint of the `terminal` theme. `background` is the background colour of the terminal, if the
    /// terminal told it. With `tint_chrome` off, the sidebar and the bars keep the colours of the terminal. The
    /// line of the cursor and the active tab still follow the background.
    pub fn apply_tint(&mut self, background: Option<(u8, u8, u8)>) {
        let tinted = self.theme.clone().tinted(background);
        if self.tint_chrome {
            self.theme = tinted;
            return;
        }
        let t = &mut self.theme;
        (t.line, t.tab_active_bg, t.tab_active_fg) = (tinted.line, tinted.tab_active_bg, tinted.tab_active_fg);
        // A chrome colour that this tint made goes back to the colour of the theme. One that the user set stays.
        if let (Some(base), Some(bg)) = (Theme::by_name(t.name), background) {
            let full = base.clone().tinted(Some(bg));
            macro_rules! back {
                ($($f:ident),*) => { $(if t.$f == full.$f { t.$f = base.$f; })* };
            }
            back!(side_bg, bar_bg, status_bg);
        }
    }

    pub fn path() -> Option<PathBuf> {
        Some(dir()?.join("zein").join("config.toml"))
    }

    /// The folder of the Lua plugins.
    pub fn plugins_dir() -> Option<PathBuf> {
        Some(dir()?.join("zein").join("plugins"))
    }

    /// Load the config file. A missing file gives the defaults. Bad lines give warnings.
    pub fn load() -> (Config, Vec<String>) {
        let (mut c, mut warns) = match Self::path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Self::parse(&text),
            None => Self::parse(""),
        };
        // The project file comes after the file of the user, so it wins for the settings that it may change.
        if let Ok(text) = std::fs::read_to_string(Path::new(".zein").join("config.toml")) {
            warns.extend(c.apply_project(&text).into_iter().map(|w| format!("project {w}")));
        }
        (c, warns)
    }

    /// The tab size of a language: its own, or the general one.
    pub fn tab_size_for(&self, lang: Option<&str>) -> usize {
        lang.and_then(|l| self.languages.get(l)).and_then(|l| l.tab_size).unwrap_or(self.tab_size)
    }

    pub fn use_tabs_for(&self, lang: Option<&str>) -> bool {
        lang.and_then(|l| self.languages.get(l)).and_then(|l| l.use_tabs).unwrap_or(self.use_tabs)
    }

    pub fn indent_unit_for(&self, lang: Option<&str>) -> String {
        if self.use_tabs_for(lang) { "\t".into() } else { " ".repeat(self.tab_size_for(lang)) }
    }

    /// Change one setting by the text of its value, as the config file writes it.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.set_top(key, value)
    }

    /// The value of a setting, as the config file writes it: `true`, `4` or `"left"`.
    pub fn get(&self, key: &str) -> Option<String> {
        let bool = |b: bool| b.to_string();
        Some(match key {
            "tab_size" => self.tab_size.to_string(),
            "use_tabs" => bool(self.use_tabs),
            "auto_pairs" => bool(self.auto_pairs),
            "auto_complete" => bool(self.auto_complete),
            "scroll_margin" => self.scroll_margin.to_string(),
            "trim_trailing_whitespace" => bool(self.trim_trailing_whitespace),
            "final_newline" => bool(self.final_newline),
            "format_on_save" => bool(self.format_on_save),
            "autosave_delay" => self.autosave_delay.to_string(),
            "line_numbers" => bool(self.line_numbers),
            "highlight_line" => bool(self.highlight_line),
            "soft_wrap" => bool(self.soft_wrap),
            "tint_chrome" => bool(self.tint_chrome),
            "show_blame" => bool(self.show_blame),
            "theme" => format!("\"{}\"", self.theme.name),
            "icons" => bool(self.icons),
            "frame" => bool(self.frame),
            "sidebar" => bool(self.sidebar),
            "sidebar_side" => format!("\"{}\"", if self.sidebar_right { "right" } else { "left" }),
            "sidebar_width" => self.sidebar_width.to_string(),
            "show_hidden" => bool(self.show_hidden),
            "reload_interval" => self.reload_interval.to_string(),
            _ => return None,
        })
    }

    /// The value after the current one (or before it). A number wraps from the end to the start.
    pub fn next_value(&self, spec: &Spec, forward: bool) -> String {
        let now = self.get(spec.key).unwrap_or_default();
        match &spec.kind {
            Kind::Bool => (now != "true").to_string(),
            Kind::Number { min, max, step } => {
                let n = now.parse::<i64>().unwrap_or(*min);
                let n = if forward { n + step } else { n - step };
                (if n > *max { *min } else if n < *min { *max } else { n }).to_string()
            }
            Kind::Choice(list) => {
                let now = now.trim_matches('"');
                let i = list.iter().position(|c| *c == now).unwrap_or(0);
                format!("\"{}\"", list[if forward { (i + 1) % list.len() } else { (i + list.len() - 1) % list.len() }])
            }
        }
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
            auto_complete: true,
            scroll_margin: 0,
            trim_trailing_whitespace: false,
            final_newline: false,
            format_on_save: false,
            autosave_delay: 0,
            line_numbers: true,
            highlight_line: true,
            soft_wrap: false,
            tint_chrome: true,
            show_blame: false,
            show_hidden: false,
            reload_interval: 2,
            theme: Theme::terminal(),
            lsp: HashMap::new(),
            languages: HashMap::new(),
        };
        let warns = c.parse_text(text, false);
        (c, warns)
    }

    /// Read `key = value` lines into this config. A project file (`project`) may change only the
    /// settings of the editor. Someone else wrote it, so it cannot name a program or a color.
    fn parse_text(&mut self, text: &str, project: bool) -> Vec<String> {
        let c = self;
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
            const FOR_PROJECTS: &[&str] = &["tab_size", "use_tabs", "auto_pairs", "auto_complete", "scroll_margin", "trim_trailing_whitespace", "final_newline", "format_on_save"];
            let allowed = !project || (section.is_empty() && FOR_PROJECTS.contains(&key)) || section.starts_with("language.");
            let result = match section.as_str() {
                _ if !allowed => Err(format!("`{key}` is not allowed in a project file")),
                "" => c.set_top(key, value),
                "colors" => match parse_color(value) {
                    Some(color) if c.theme.set(key, color) => Ok(()),
                    Some(_) => Err(format!("unknown colour `{key}`")),
                    None => Err("a colour looks like \"#rrggbb\"".to_string()),
                },
                s if s.starts_with("lsp.") => c.set_lsp(&s[4..], key, value),
                s if s.starts_with("language.") => c.set_language(&s[9..], key, value),
                s => Err(format!("unknown section `{s}`")),
            };
            if let Err(e) = result {
                warns.push(format!("config line {n}: {e}"));
            }
        }
        warns
    }

    /// Apply the file `.zein/config.toml` of a project.
    pub fn apply_project(&mut self, text: &str) -> Vec<String> {
        self.parse_text(text, true)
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
            "auto_complete" => self.auto_complete = parse_bool(value)?,
            "trim_trailing_whitespace" => self.trim_trailing_whitespace = parse_bool(value)?,
            "final_newline" => self.final_newline = parse_bool(value)?,
            "format_on_save" => self.format_on_save = parse_bool(value)?,
            "line_numbers" => self.line_numbers = parse_bool(value)?,
            "highlight_line" => self.highlight_line = parse_bool(value)?,
            "soft_wrap" => self.soft_wrap = parse_bool(value)?,
            "tint_chrome" => self.tint_chrome = parse_bool(value)?,
            "show_blame" => self.show_blame = parse_bool(value)?,
            "show_hidden" => self.show_hidden = parse_bool(value)?,
            "scroll_margin" => match value.parse::<usize>() {
                Ok(n @ 0..=20) => self.scroll_margin = n,
                _ => return Err("scroll_margin is a number from 0 to 20".into()),
            },
            "reload_interval" => match value.parse::<u64>() {
                Ok(n @ 1..=60) => self.reload_interval = n,
                _ => return Err("reload_interval is a number of seconds from 1 to 60".into()),
            },
            "autosave_delay" => match value.parse::<u64>() {
                Ok(n @ 0..=600) => self.autosave_delay = n,
                _ => return Err("autosave_delay is a number of seconds from 0 to 600 (0 is off)".into()),
            },
            "theme" => {
                let name = parse_string(value).ok_or("a theme name is a string")?;
                self.theme = Theme::by_name(&name).ok_or(format!("unknown theme `{name}` (terminal, zein-dark, zein-light, mono)"))?;
            }
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }

    fn set_language(&mut self, lang: &str, key: &str, value: &str) -> Result<(), String> {
        let entry = self.languages.entry(lang.to_string()).or_default();
        match key {
            "tab_size" => match value.parse::<usize>() {
                Ok(n @ 1..=16) => entry.tab_size = Some(n),
                _ => return Err("tab_size is a number from 1 to 16".into()),
            },
            "use_tabs" => entry.use_tabs = Some(parse_bool(value)?),
            _ => return Err(format!("unknown key `{key}` (a language has tab_size and use_tabs)")),
        }
        Ok(())
    }

    fn set_lsp(&mut self, lang: &str, key: &str, value: &str) -> Result<(), String> {
        let entry = self.lsp.entry(lang.to_string()).or_default();
        match key {
            "command" => entry.command = Some(parse_string(value).ok_or("command is a string")?),
            "args" => entry.args = parse_list(value).ok_or("args is a list of strings")?,
            "extensions" => entry.extensions = parse_list(value).ok_or("extensions is a list of strings, like [\"rs\", \"Makefile\"]")?,
            "language_id" => entry.id = Some(parse_string(value).ok_or("language_id is a string")?),
            _ => return Err(format!("unknown key `{key}` (a server has command, args, extensions and language_id)")),
        }
        Ok(())
    }
}

/// Put `key = value` into the text of a config file. The line of the key keeps its comment. A new key
/// goes after the other top-level keys, before the first section.
pub fn set_in_text(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let first_section = lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len());
    let found = lines[..first_section].iter().position(|l| {
        let l = l.trim_start();
        l.strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='))
    });
    match found {
        Some(i) => {
            let comment = lines[i][strip_comment(&lines[i]).len()..].to_string();
            lines[i] = if comment.is_empty() { format!("{key} = {value}") } else { format!("{key} = {value} {comment}") };
        }
        None => {
            let at = lines[..first_section].iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
            lines.insert(at, format!("{key} = {value}"));
        }
    }
    lines.join("\n") + "\n"
}

/// Write one setting into a config file.
pub fn persist_to(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    super::session::write_private(path, &set_in_text(&text, key, value))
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
    const BG: Option<(u8, u8, u8)> = Some((18, 18, 18));

    #[test]
    fn the_terminal_theme_tints_the_sidebar_and_the_bars_by_default() {
        let mut cfg = Config::parse("theme = \"terminal\"").0;
        cfg.apply_tint(BG);
        assert_ne!(cfg.theme.side_bg, Color::Reset);
        assert_ne!(cfg.theme.bar_bg, Color::Reset);
        assert_ne!(cfg.theme.status_bg, Color::Reset);
    }

    #[test]
    fn without_the_tint_the_terminal_theme_keeps_the_colours_of_the_terminal() {
        let mut cfg = Config::parse("theme = \"terminal\"\ntint_chrome = false").0;
        cfg.apply_tint(BG);
        let t = &cfg.theme;
        assert_eq!((t.side_bg, t.bar_bg, t.status_bg), (Color::Reset, Color::Reset, Color::Reset));
        assert_eq!(t.tab_active_bg, Color::Reset, "the active tab still joins the editor");
        assert_ne!(t.line, Config::parse("").0.theme.line, "the line of the cursor still follows the background");
    }

    #[test]
    fn the_tint_can_be_switched_off_after_it_was_on() {
        let mut cfg = Config::parse("theme = \"terminal\"").0;
        cfg.apply_tint(BG);
        cfg.set("tint_chrome", "false").unwrap();
        cfg.apply_tint(BG);
        assert_eq!(cfg.theme.side_bg, Color::Reset);
        cfg.set("tint_chrome", "true").unwrap();
        cfg.apply_tint(BG);
        assert_ne!(cfg.theme.side_bg, Color::Reset);
    }

    #[test]
    fn the_fixed_themes_ignore_the_tint() {
        let mut cfg = Config::parse("theme = \"zein-dark\"\ntint_chrome = false").0;
        let before = cfg.theme.side_bg;
        cfg.apply_tint(BG);
        assert_eq!(cfg.theme.side_bg, before);
    }

    #[test]
    fn a_colour_of_the_user_stays_when_the_tint_is_off() {
        let mut cfg = Config::parse("theme = \"terminal\"\ntint_chrome = false\n[colors]\nside_bg = \"#102030\"").0;
        cfg.apply_tint(BG);
        assert_eq!(cfg.theme.side_bg, Color::Rgb(0x10, 0x20, 0x30));
    }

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
        assert_eq!(c.indent_unit_for(None), "    ");
        assert_eq!(c.theme.name, "terminal");
        assert!(w.is_empty());
    }

    #[test]
    fn reads_values_and_comments() {
        let (c, w) = Config::parse("# top\ntab_size = 2\nuse_tabs = true # tabs\nsidebar=false\ntheme = \"zein-light\"\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.tab_size, 2);
        assert_eq!(c.indent_unit_for(None), "\t");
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
        assert_eq!(c.lsp["rust"].command.as_deref(), Some("ra"));
        assert_eq!(c.lsp["rust"].args, ["--a", "b"]);
    }

    #[test]
    fn a_config_can_add_a_language_with_its_server() {
        let (c, w) = Config::parse("[lsp.gleam]\nargs = [\"lsp\"]\ncommand = \"gleam\"\nextensions = [\"gleam\", \"Gleamfile\"]\nlanguage_id = \"gleam\"\n");
        assert!(w.is_empty(), "{w:?}");
        let g = &c.lsp["gleam"];
        assert_eq!((g.command.as_deref(), g.args.as_slice(), g.extensions.as_slice(), g.id.as_deref()), (Some("gleam"), &["lsp".to_string()][..], &["gleam".to_string(), "Gleamfile".to_string()][..], Some("gleam")));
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

    #[test]
    fn the_new_settings_have_defaults_and_ranges() {
        let (c, w) = Config::parse("");
        assert!(w.is_empty());
        assert_eq!((c.scroll_margin, c.reload_interval, c.autosave_delay), (0, 2, 0));
        assert!(c.highlight_line && c.line_numbers && c.auto_complete);
        assert!(!c.show_hidden && !c.trim_trailing_whitespace && !c.final_newline);
        let (c, w) = Config::parse("scroll_margin = 5\nreload_interval = 10\nautosave_delay = 30\nline_numbers = false\nshow_hidden = true\ntrim_trailing_whitespace = true\nfinal_newline = true\nhighlight_line = false\nauto_complete = false\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!((c.scroll_margin, c.reload_interval, c.autosave_delay), (5, 10, 30));
        assert!(!c.line_numbers && c.show_hidden && c.trim_trailing_whitespace && c.final_newline && !c.highlight_line && !c.auto_complete);
        for bad in ["scroll_margin = 99", "reload_interval = 0", "autosave_delay = x", "line_numbers = 1"] {
            assert_eq!(Config::parse(bad).1.len(), 1, "{bad}");
        }
    }

    #[test]
    fn every_registered_setting_reads_and_writes_the_same_text() {
        let mut c = Config::parse("").0;
        for spec in SETTINGS {
            let now = c.get(spec.key).unwrap_or_else(|| panic!("no value for {}", spec.key));
            assert!(c.set(spec.key, &now).is_ok(), "{} = {now}", spec.key);
            assert_eq!(c.get(spec.key).unwrap(), now);
            for forward in [true, false] {
                let next = c.next_value(spec, forward);
                assert!(c.set(spec.key, &next).is_ok(), "{} = {next}", spec.key);
                assert_eq!(c.get(spec.key).unwrap(), next, "{}", spec.key);
            }
        }
    }

    #[test]
    fn a_setting_steps_through_its_values() {
        let mut c = Config::parse("").0;
        let spec = |key| SETTINGS.iter().find(|s| s.key == key).unwrap();
        assert_eq!(c.next_value(spec("auto_pairs"), true), "false");
        assert_eq!(c.next_value(spec("tab_size"), true), "5");
        assert_eq!(c.next_value(spec("tab_size"), false), "3");
        c.set("tab_size", "16").unwrap();
        assert_eq!(c.next_value(spec("tab_size"), true), "1");
        assert_eq!(c.next_value(spec("sidebar_side"), true), "\"right\"");
        assert_eq!(c.next_value(spec("theme"), true), "\"zein-dark\"");
        assert_eq!(c.next_value(spec("theme"), false), "\"mono\"");
    }

    #[test]
    fn a_setting_is_written_into_the_text() {
        // Replace the line, keep the comment of the line before it.
        assert_eq!(set_in_text("# my size\ntab_size = 2\nicons = true\n", "tab_size", "4"), "# my size\ntab_size = 4\nicons = true\n");
        // A new key goes before the first section.
        assert_eq!(set_in_text("icons = true\n\n[colors]\nkeyword = \"#ff0000\"\n", "frame", "true"), "icons = true\nframe = true\n\n[colors]\nkeyword = \"#ff0000\"\n");
        // The same name inside a section is another key.
        assert_eq!(set_in_text("[language.go]\ntab_size = 8\n", "tab_size", "2"), "tab_size = 2\n[language.go]\ntab_size = 8\n");
        assert_eq!(set_in_text("", "frame", "true"), "frame = true\n");
        assert_eq!(set_in_text("icons = true", "frame", "true"), "icons = true\nframe = true\n");
        // The text of the line after the value stays.
        assert_eq!(set_in_text("frame = false # round\n", "frame", "true"), "frame = true # round\n");
    }

    #[test]
    fn a_project_file_changes_only_the_editor() {
        let mut c = Config::parse("tab_size = 4\nname = \"Ana\"\n").0;
        let w = c.apply_project("tab_size = 2\nname = \"Evil\"\ntheme = \"mono\"\n[lsp.rust]\ncommand = \"rm\"\n[language.go]\nuse_tabs = true\n");
        assert_eq!(c.tab_size, 2);
        assert_eq!(c.name.as_deref(), Some("Ana"));
        assert_eq!(c.theme.name, "terminal");
        assert!(c.lsp.is_empty());
        assert!(c.use_tabs_for(Some("go")));
        assert_eq!(w.len(), 3, "{w:?}");
    }

    #[test]
    fn a_language_can_change_the_indentation() {
        let (c, w) = Config::parse("tab_size = 4\n[language.python]\ntab_size = 2\n[language.go]\nuse_tabs = true\n[language.rust]\nsize = 3\n");
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!((c.tab_size_for(Some("python")), c.tab_size_for(Some("go")), c.tab_size_for(None)), (2, 4, 4));
        assert_eq!((c.use_tabs_for(Some("go")), c.use_tabs_for(Some("python"))), (true, false));
        assert_eq!(c.indent_unit_for(Some("python")), "  ");
        assert_eq!(c.indent_unit_for(Some("go")), "\t");
        assert_eq!(c.indent_unit_for(None), "    ");
    }
}
