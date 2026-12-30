# Config file

Press `Ctrl+K` and choose **Settings**, or click the gear in the toolbar.
Press Up and Down to pick a setting. Press Left and Right (or Enter) to change its value.
The change works at once, and Zein writes it to the config file. Your comments and other lines stay.
Press Esc to close the dialog. The last row, **Edit config.toml**, opens the file for the settings that the dialog does not show.

The file is `~/.config/zein/config.toml`. If `XDG_CONFIG_HOME` is set, it is `$XDG_CONFIG_HOME/zein/config.toml`. Without the file, the editor uses the defaults. A bad line gives a message in the status bar at start. The editor ignores that line.

The editor reads a small part of TOML: `key = value` lines, `[section]` headers and `#` comments. A value is a string in quotes, a number, `true`, `false` or a list of strings.

```toml
tab_size = 4          # 1 to 16
use_tabs = false      # true: Tab inserts a tab char
name = "Ana"         # the name in the greeting of the start menu (default: your system user name)
sidebar = true        # show the sidebar at start
sidebar_side = "left" # "left" or "right"
icons = true          # Set this to false if your terminal cannot show Nerd Font icons.
frame = false         # Draw separate frames around the sidebar and the editor in windows with 16 rows or more.
sidebar_width = 28    # 10 to 80 columns. Drag the border or press Alt+. and Alt+, to change it
auto_pairs = true     # add the closing bracket or quote
auto_complete = true  # open the completion list while you type (Ctrl+Space always works)
scroll_margin = 0     # 0 to 20 lines kept above and below the cursor when the view scrolls
trim_trailing_whitespace = false  # remove spaces at the end of each line when you save
final_newline = false # end the file with a line break when you save
format_on_save = false # ask the language server to format the file when you save
autosave_delay = 0    # seconds without typing before Zein saves a changed file. 0 is off
line_numbers = true
highlight_line = true # give the line of the cursor its own background
show_hidden = false   # show names that start with a dot in the sidebar (.git never shows)
reload_interval = 2   # seconds between two looks at the file on disk (1 to 60)
theme = "terminal"    # terminal, zein-dark, zein-light or mono

[colors]              # change single colours: "#rrggbb"
keyword = "#ff79c6"
selection = "#44475a"

[language.python]     # indentation of one language (tab_size and use_tabs)
tab_size = 2

[language.go]
use_tabs = true

[lsp.rust]            # the language server of a language
command = "rust-analyzer"
args = []
```

## A file for one project

The file `.zein/config.toml` in the project folder changes the settings of the editor for that project: `tab_size`, `use_tabs`, `auto_pairs`, `auto_complete`, `scroll_margin`, `trim_trailing_whitespace`, `final_newline` and `[language.NAME]`. It wins over your own file.

A project file cannot set a theme, a colour, a language server or any other key. Anyone can put a file in a repository, so Zein ignores those lines and shows a message.

The language names are `rust`, `python`, `javascript`, `typescript`, `json`, `toml`, `bash`, `go`, `c` and `markdown`. A TSX file uses `typescript`.

## Themes

`terminal` (default) uses only the 16 colours of your terminal palette, so the theme of your terminal shows through. If your terminal tells Zein its background colour (iTerm2, WezTerm, kitty, Ghostty, Alacritty, foot and VS Code do), the sidebar and the bars are a little darker than the editor. To set the colour yourself, start Zein with `ZEIN_BG=#1e1e2e`. `zein-dark` and `zein-light` use fixed colours, with a different background for the editor, the sidebar and the bars. `mono` has no syntax colours. To try a theme without the file, press `Ctrl+K` and choose "Switch theme".

## Colour names

- Syntax: `keyword`, `string`, `escape`, `comment`, `function`, `type`, `number`, `constant`, `operator`, `punctuation`, `variable`, `property`, `attribute`, `tag`, `heading`, `link`.
- Interface: `gutter`, `selection`, `accent`, `popup_bg`, `bar_bg`, `tab_active_fg`, `tab_active_bg`, `status_fg`, `status_bg`, `dir`, `error`, `warning`, `git_added`, `git_modified`, `git_deleted`.

## Language servers

Zein starts the server of a file by itself when you open the file. It picks the server from the file name. One server runs for each project and each language name.

| Name | Files | Server |
| --- | --- | --- |
| `rust` | `.rs` | `rust-analyzer` |
| `python` | `.py` | `pyright-langserver` |
| `typescript` | `.js` `.jsx` `.ts` `.tsx` and more | `typescript-language-server` |
| `go` | `.go` | `gopls` |
| `c`, `cpp` | `.c` `.h`, `.cpp` `.hpp` and more | `clangd` |
| `astro`, `vue`, `svelte` | `.astro` `.vue` `.svelte` | `astro-ls`, `vue-language-server`, `svelteserver` |
| `html`, `css`, `json` | `.html` `.css` `.scss` `.json` | `vscode-*-language-server` |
| `yaml`, `bash` | `.yml` `.yaml`, `.sh` `.bash` `.zsh` | `yaml-language-server`, `bash-language-server` |
| `java`, `kotlin`, `php`, `ruby`, `lua` | `.java` `.kt` `.php` `.rb` `.lua` | `jdtls`, `kotlin-language-server`, `intelephense`, `ruby-lsp`, `lua-language-server` |
| `zig`, `csharp`, `swift`, `dart` | `.zig` `.cs` `.swift` `.dart` | `zls`, `csharp-ls`, `sourcekit-lsp`, `dart language-server` |
| `elixir`, `haskell`, `ocaml`, `nix`, `terraform` | `.ex` `.hs` `.ml` `.nix` `.tf` | `elixir-ls`, `haskell-language-server-wrapper`, `ocamllsp`, `nil`, `terraform-ls` |
| `dockerfile` | `Dockerfile` | `docker-langserver` |

Zein looks for the program in `node_modules/.bin` of the project folder (and the folders above it) before it looks in `PATH`. A server that you install in the project works without a global install. If the program is missing, the status bar says which command installs it.

For Astro, Zein also passes the folder `node_modules/typescript/lib` of the project to the server. Run `npm install` in the project first.

To use another server for a known name, set `command` and `args`. If you set only `args`, Zein keeps the default program.

To add a language that Zein does not know, give it a name, the files that belong to it and a server:

```toml
[lsp.gleam]
command = "gleam"
args = ["lsp"]
extensions = ["gleam", "Gleamfile"]   # extensions, or exact file names
language_id = "gleam"                 # optional. The default is the name of the section
```

A section with `extensions` wins over the built-in table, so you can send `ts` files to Deno. Colours need a tree-sitter grammar that is inside Zein. A language without one still gets the server: problems, hover, definition and completion. To see the messages that the editor sends to a server, set the variable `ZEIN_LSP_LOG=/path/to/file` before you start the editor.

## Other files

- Plugins: `~/.config/zein/plugins/*.lua`. See [PLUGINS.md](PLUGINS.md).
- Sessions, the list of recent folders (`projects`) and the first-start mark: `~/.local/state/zein/` (or `$XDG_STATE_HOME/zein/`).
