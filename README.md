# modeless

A fast, modeless terminal text editor written in Rust. Typing inserts text at once. There are no Normal or Insert modes.

Status: early prototype.

## Build and run

You need the latest stable Rust.

```sh
cargo run --release -p modeless-tui -- file.txt   # open one file
cargo run --release -p modeless-tui -- a.rs b.rs  # open many files
cargo run --release -p modeless-tui               # start with an empty buffer
```

To install the `ml` command:

```sh
cargo install --path crates/tui
ml file.txt
```

## Keys

| Key | Action |
| --- | --- |
| Arrows, Home, End, PageUp, PageDown | Move the cursor |
| Shift + movement key | Select text |
| Ctrl+S | Save |
| Ctrl+N | New tab |
| Ctrl+W | Close tab (press twice if unsaved) |
| Ctrl+PageUp / Ctrl+PageDown | Previous / next tab |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+E | Move focus between sidebar and editor |
| Ctrl+Q | Quit (press twice if unsaved) |

In the sidebar: Up and Down move, Enter opens a file or folder, Esc returns to the editor.

Mouse: click to place the cursor, drag to select, use the wheel to scroll, click a tab to switch, click `✕` to close.

## Layout

- `crates/core` - text engine (`ropey`), cursor, selection, file I/O
- `crates/tui` - `ratatui` frontend, binary `ml`
- `crates/plugin` - Lua plugin host (placeholder)
- `crates/lsp` - optional LSP client (placeholder)

## Not done yet

Undo and redo, find, fuzzy file finder, clipboard, syntax highlighting, Lua plugins, LSP.

## Test

```sh
cargo test
```
