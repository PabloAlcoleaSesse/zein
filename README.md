# Zen Editor

A fast, calm, modeless terminal text editor written in Rust. Typing inserts text at once. There are no Normal or Insert modes. You do not need to learn commands: press `Ctrl+K` and the editor lists them all.

Zen is for people who want the speed of Neovim and the ease of Zed, in the terminal.

Status: first usable version. It is good for daily editing. Read "Known limits" before you rely on it.

## Install

You need the latest stable Rust and a C compiler (the grammars and Lua are compiled from C).

```sh
cargo install --path crates/tui   # installs the `zen` command
zen file.txt                      # open one file
zen a.rs b.rs                     # open many files
zen                               # open the files of the last session in this folder
```

To build without installing: `cargo build --release`. The binary is `target/release/zen`.

## Keys

Press `Ctrl+K` (or `F1`) to open the command palette. Type a part of a command name to find it. The palette shows the key of each command.

| Key | Action |
| --- | --- |
| Ctrl+K or F1 | Command palette |
| Ctrl+P | Go to file (fuzzy search, respects `.gitignore` in a git project) |
| Ctrl+T | Search in all files of the project |
| Ctrl+S | Save |
| Arrows, Home, End, PageUp, PageDown | Move the cursor |
| Shift + movement key | Select text |
| Ctrl or Alt + Left / Right | Move by word (add Shift to select) |
| Ctrl or Alt + Backspace | Delete the word before the cursor |
| Ctrl+A | Select all |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste (needs a selection to copy) |
| Ctrl+D | Duplicate the line or the selected lines |
| Alt+Up / Alt+Down | Move the line or the selected lines |
| Tab / Shift+Tab | Indent / unindent the selected lines |
| Ctrl+F | Find. Enter or Down: next. Up: previous. Esc: close |
| Ctrl+R | Find and replace. Tab: change field. Enter: replace one. Alt+Enter: replace all |
| Alt+R | Turn regular expressions on or off in Find (also in the palette) |
| Ctrl+G | Go to line |
| F12 | Go to definition (language server) |
| F2 | Show information about the code under the cursor |
| Ctrl+Space | Complete the word |
| F8 | Go to the next problem |
| Ctrl+O | Split the editor (up to four panes side by side) |
| F6 | Move to the next pane |
| Ctrl+N | New tab |
| Ctrl+W | Close tab (press twice if unsaved) |
| Ctrl+PageUp / Ctrl+PageDown | Previous / next tab |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+E | Move focus between sidebar and editor |
| Ctrl+Q | Quit (press twice if unsaved) |

A search with a lower case query ignores case. A search with a capital letter matches case. To find text across lines, open Find with a selection or paste text into the Find field.

With regular expressions on, Find and replace use the [regex syntax](https://docs.rs/regex/latest/regex/#syntax). Use `$1` in the replacement for group 1. A pattern matches one line at a time, and it skips empty matches. A pattern with no capital letters ignores case.

In the sidebar: Up and Down move, Enter opens a file or folder, Esc returns to the editor.

Mouse: click to place the cursor, drag to select, use the wheel to scroll, click a tab to switch, click `✕` to close, click a pane to focus it.

Some commands have no key. Find them in the palette: Switch theme, Open the tutorial, Close the pane.

## What it does

- **Editing:** undo and redo, clipboard, word movement, line commands, auto indent, bracket and quote pairs.
- **Syntax colours:** tree-sitter for Rust, Python, JavaScript, TypeScript, JSON, TOML, Bash, Go, C and Markdown. The work runs on a worker thread.
- **Language servers:** problems (underlined, with the message in the status bar), hover, go to definition and completion. Defaults: `rust-analyzer`, `pyright-langserver`, `typescript-language-server`, `gopls`, `clangd`. A server must be on your `PATH`. Change them in the config file.
- **Git:** gutter marks show added, changed and removed lines, including unsaved edits. The sidebar shows the saved Git status.
- **Panes:** each pane has its own cursor and selection, even when two panes show the same file.
- **Session:** `zen` without file names opens the files of the last session in the same folder, with the cursor and scroll position.
- **File safety:** saves replace the file atomically and keep its permission bits. For a symbolic link, Zen saves its target.
- **External changes:** Zen checks files when the window gets focus or when you switch tabs. It reloads clean tabs and asks before it overwrites a changed file.
- **Recovery:** Zen writes unsaved text in plain text about once a second. It stores copies under `~/.local/state/zen/recovery/`, or under `$XDG_STATE_HOME/zen/recovery/` if set. On Unix, only your user can read the copies. Zen removes a copy when you save the file or quit normally. After a crash, Zen offers to recover the text when you next start it in the same project.
- **Plugins:** Lua files add commands and react to events. See [docs/PLUGINS.md](docs/PLUGINS.md).
- **Config:** tab size, theme, colours and language servers. See [docs/CONFIG.md](docs/CONFIG.md).

## Clipboard

Copy and cut send the text to the system clipboard with the OSC 52 terminal code. Some terminals block OSC 52 or do not support it. Ctrl+V then pastes from an internal clipboard. To paste text from other programs, use the paste key of your terminal (for example Cmd+V). The editor receives it as one paste.

## Speed

Measured with the release binary in a pseudo-terminal. Run `python3 scripts/bench_tui.py target/release/zen` and `cargo run --release -p zen-core --example bench` to repeat it.

| What | Time |
| --- | --- |
| First frame | 4 ms (small file), 20 ms (4 MB file) |
| Key press to screen | about 1 ms |
| Open a 100 MB file (core only) | 55 ms |
| Find, no match, in 100 MB | 21 ms |
| Find with a regular expression, no match, in 100 MB | about 700 ms |
| Colour 100 KB of Rust (worker thread) | 13 ms |

The release binary is about 10 MB. It contains the grammars and the Lua engine.

## Known limits

- Project search and regular expressions work on one line at a time. A regular expression search is much slower than the plain search in a very large file.
- Syntax colours can take longer to appear in large files. The worker parses the whole file.
- Language servers that require full sync get the whole text on each update.
- Recovery cannot include edits after the last recovery write. A recovered tab asks before it overwrites an existing file.
- Plugins are trusted code. They can use `io` and `os`.
- The editor is tested on macOS and Linux x86_64. Windows remains untested.

## Layout

- `crates/core`: text engine (`ropey`), cursor, selection, undo, find, project search, fuzzy match
- `crates/syntax`: tree-sitter colours
- `crates/lsp`: language server client
- `crates/plugin`: Lua plugin host
- `crates/tui`: the editor window (`ratatui`), binary `zen`
- `scripts/`: end-to-end checks and speed checks
- `docs/`: config, plugins and roadmap

## Test

```sh
cargo test                                   # unit tests
cargo build --release
python3 -I scripts/e2e.py "$PWD/target/release/zen"    # runs the real editor in a pseudo-terminal
```

The end-to-end script needs `python3` and `git`. It also checks the language server if `go` and `gopls` are installed.
