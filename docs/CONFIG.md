# Config file

The file is `~/.config/zen/config.toml`. If `XDG_CONFIG_HOME` is set, it is `$XDG_CONFIG_HOME/zen/config.toml`. Without the file, the editor uses the defaults. A bad line gives a message in the status bar at start. The editor ignores that line.

The editor reads a small part of TOML: `key = value` lines, `[section]` headers and `#` comments. A value is a string in quotes, a number, `true`, `false` or a list of strings.

```toml
tab_size = 4          # 1 to 16
use_tabs = false      # true: Tab inserts a tab char
sidebar = true        # show the sidebar at start
auto_pairs = true     # add the closing bracket or quote
theme = "zen-dark"    # zen-dark, zen-light or mono

[colors]              # change single colours: "#rrggbb"
keyword = "#ff79c6"
selection = "#44475a"

[lsp.rust]            # the language server of a language
command = "rust-analyzer"
args = []
```

## Themes

`zen-dark` (default), `zen-light` and `mono` (no syntax colours). To try a theme without the file, press `Ctrl+K` and choose "Switch theme".

## Colour names

- Syntax: `keyword`, `string`, `escape`, `comment`, `function`, `type`, `number`, `constant`, `operator`, `punctuation`, `variable`, `property`, `attribute`, `tag`, `heading`, `link`.
- Interface: `gutter`, `selection`, `accent`, `popup_bg`, `bar_bg`, `tab_active_fg`, `tab_active_bg`, `status_fg`, `status_bg`, `dir`, `error`, `warning`, `git_added`, `git_modified`, `git_deleted`.

## Language servers

The language names are `rust`, `python`, `javascript`, `typescript`, `go` and `c`. Set `command` and `args` to use another server. To see the messages that the editor sends to a server, set the variable `ZEN_LSP_LOG=/path/to/file` before you start the editor.

## Other files

- Plugins: `~/.config/zen/plugins/*.lua`. See [PLUGINS.md](PLUGINS.md).
- Sessions and the first-start mark: `~/.local/state/zen/` (or `$XDG_STATE_HOME/zen/`).
