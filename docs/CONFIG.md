# Config file

Click the gear in the toolbar or choose **Settings** from the command palette.
Click a row or press Enter to change its value for this session.
Press Esc to close the pane.

To keep a change for future sessions, choose **Edit config.toml**.
Edit the file and press `Ctrl+S`. Zein reads the file at the next start.

The file is `~/.config/zein/config.toml`. If `XDG_CONFIG_HOME` is set, it is `$XDG_CONFIG_HOME/zein/config.toml`. Without the file, the editor uses the defaults. A bad line gives a message in the status bar at start. The editor ignores that line.

The editor reads a small part of TOML: `key = value` lines, `[section]` headers and `#` comments. A value is a string in quotes, a number, `true`, `false` or a list of strings.

```toml
tab_size = 4          # 1 to 16
use_tabs = false      # true: Tab inserts a tab char
name = "Ana"         # the name in the greeting of the start menu (default: your system user name)
sidebar = true        # show the sidebar at start
sidebar_side = "left" # "left" or "right"
icons = true          # Nerd Font icons in the sidebar and the top bar. Set false without a Nerd Font
frame = false         # true: a rounded line around the editor. It also separates the files from the code (needs a window of 16 rows or more)
sidebar_width = 28    # 10 to 80 columns. Drag the border or press Alt+. and Alt+, to change it
auto_pairs = true     # add the closing bracket or quote
theme = "terminal"    # terminal, zein-dark, zein-light or mono

[colors]              # change single colours: "#rrggbb"
keyword = "#ff79c6"
selection = "#44475a"

[lsp.rust]            # the language server of a language
command = "rust-analyzer"
args = []
```

## Themes

`terminal` (default) uses only the 16 colours of your terminal palette, so the theme of your terminal shows through. If your terminal tells Zein its background colour (iTerm2, WezTerm, kitty, Ghostty, Alacritty, foot and VS Code do), the sidebar and the bars are a little darker than the editor. To set the colour yourself, start Zein with `ZEIN_BG=#1e1e2e`. `zein-dark` and `zein-light` use fixed colours, with a different background for the editor, the sidebar and the bars. `mono` has no syntax colours. To try a theme without the file, press `Ctrl+K` and choose "Switch theme".

## Colour names

- Syntax: `keyword`, `string`, `escape`, `comment`, `function`, `type`, `number`, `constant`, `operator`, `punctuation`, `variable`, `property`, `attribute`, `tag`, `heading`, `link`.
- Interface: `gutter`, `selection`, `accent`, `popup_bg`, `bar_bg`, `tab_active_fg`, `tab_active_bg`, `status_fg`, `status_bg`, `dir`, `error`, `warning`, `git_added`, `git_modified`, `git_deleted`.

## Language servers

The language names are `rust`, `python`, `javascript`, `typescript`, `go` and `c`. Set `command` and `args` to use another server. To see the messages that the editor sends to a server, set the variable `ZEIN_LSP_LOG=/path/to/file` before you start the editor.

## Other files

- Plugins: `~/.config/zein/plugins/*.lua`. See [PLUGINS.md](PLUGINS.md).
- Sessions, the list of recent folders (`projects`) and the first-start mark: `~/.local/state/zein/` (or `$XDG_STATE_HOME/zein/`).
