# Zein Editor

**A fast, modeless terminal text editor. Type to insert text. Press `Ctrl+K` to see every command.**

![Zein in Ghostty: several cursors in a Rust file](docs/media/ghostty-multicursor.png)

[Watch the 95 second demo (MP4)](docs/media/ghostty-demo.mp4). It uses the default `terminal` theme, so Zein takes the colours of the terminal.

Zein has no Normal or Insert modes, so you do not need to learn commands first. It is for people who want the speed of Neovim and the ease of Zed, in the terminal.

Status: first usable version. It is good for daily editing. Read "Known limits" before you rely on it.

## Gallery

These clips use the `zein-dark` theme.

| | |
| --- | --- |
| ![The command palette](docs/media/palette.gif) **Command palette.** Every command, with its key. | ![Several cursors](docs/media/multicursor.gif) **Several cursors.** `Ctrl+D` adds the next match. |
| ![Language server](docs/media/lsp.gif) **Language server.** Format, rename, references and symbols. | ![Git](docs/media/git.gif) **Git.** Marks in the gutter, blame, changes and the graph. |
| ![Soft wrap](docs/media/wrap.gif) **Soft wrap.** Long lines continue on the next rows. | ![Settings](docs/media/settings.gif) **Settings.** Change an option or a theme in the dialog. |
| ![Project search](docs/media/search.gif) **Project search.** `Ctrl+T` finds text in all files. | |

## Screenshots in Ghostty

The `terminal` theme uses the colours of your terminal. The pictures show it in Ghostty with the panels kept clear (`tint_chrome = false`).

| | |
| --- | --- |
| ![The start screen](docs/media/ghostty-start.png) | ![Several cursors](docs/media/ghostty-multicursor.png) |
| ![The command palette](docs/media/ghostty-palette.png) | ![Project search](docs/media/ghostty-search.png) |
| ![Settings](docs/media/ghostty-settings.png) | ![Find references](docs/media/ghostty-references.png) |

## Themes

Press `Ctrl+K` and choose "Switch theme", or set `theme` in the config file. `terminal` (the default) uses your terminal colours. The others use fixed colours.

| `zein-dark` | `zein-light` | `mono` |
| --- | --- | --- |
| ![zein-dark](docs/media/theme-zein-dark.png) | ![zein-light](docs/media/theme-zein-light.png) | ![mono](docs/media/theme-mono.png) |

The pictures come from fake projects. To make the GIFs again, run `docs/media/record.sh` (it needs [VHS](https://github.com/charmbracelet/vhs)). `docs/media/live-demo.sh` plays the same kind of session in your own terminal, for a screen recording.

## Requirements

- A terminal with true colour. The default theme `terminal` also works with 16 colours.
- Optional: a [Nerd Font](https://www.nerdfonts.com/) for the icons. Set `icons = false` in the config file to turn them off.
- A terminal that supports the OSC 52 code for the system clipboard. See "Clipboard".
- macOS or Linux. Windows is not supported, because the editor uses Unix sockets.
- To build Zein, use Rust 1.90 or newer, Go 1.26 or newer, and a C compiler. Keep cgo enabled.
  Cargo builds the Bubble Tea interface and links it into `zein`. You do not need Go to run the binary.

## Install

Install with Homebrew (macOS and Linux x86_64):

```sh
brew install PabloAlcoleaSesse/zein/zein
```

Homebrew 7 may ask you to trust the tap first. Run `brew trust PabloAlcoleaSesse/zein`.

Or install from GitHub:

```sh
cargo install --git https://github.com/PabloAlcoleaSesse/zein zein-tui --locked
```

This builds the package `zein-tui` and installs the command `zein`.

Or install from a local clone. The script `scripts/install.sh` removes the old `zein-tui` and runs `cargo install --path crates/tui --locked`. It installs the folder where it is, and it prints the branch. Use `scripts/install.sh <branch or commit>` to install another version. The first build downloads the Rust crates and Go modules.

```sh
git clone https://github.com/PabloAlcoleaSesse/zein
cd zein
scripts/install.sh
```

Or download an archive from the [releases page](https://github.com/PabloAlcoleaSesse/zein/releases). It has a build for macOS (Apple silicon and Intel) and for Linux (x86_64 and arm64), and a `SHA256SUMS` file.

```sh
shasum -a 256 -c SHA256SUMS --ignore-missing
tar xzf zein-v0.1.0-aarch64-apple-darwin.tar.gz
cd zein-v0.1.0-aarch64-apple-darwin && ./zein
```

The macOS binaries are not signed. If you download one with a browser, macOS blocks it. Remove the mark with `xattr -d com.apple.quarantine zein`. A download with `curl` has no mark.

## First run

```sh
zein file.txt                      # open one file
zein a.rs b.rs                     # open many files
zein                               # show the start menu for this folder
zein ~/dev/project                 # show the start menu for another folder
```

Press `Ctrl+K` to list the commands. Press `Ctrl+Q` to quit.

To build without installing: `cargo build --release`. The binary is `target/release/zein`.

## Keys

You can change any key. Choose "Edit the keymap file" in the palette. See [docs/CONFIG.md](docs/CONFIG.md#keymap).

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
| Ctrl+D | Select the word, then add the next match as a new cursor. Typing, Backspace and Delete then work at every cursor. Any other key, or Esc, goes back to one cursor |
| Ctrl+Shift+D or Alt+Shift+Down | Duplicate the line or the selected lines (use Alt+Shift+Down if your terminal cannot send Ctrl+Shift+D) |
| Alt+Up / Alt+Down | Move the line or the selected lines |
| Tab / Shift+Tab | Indent / unindent the selected lines |
| Ctrl+F | Find. Enter or Down: next. Up: previous. Esc: close |
| Ctrl+R | Find and replace. Tab: change field. Enter: replace one. Alt+Enter: replace all |
| Alt+R | Turn regular expressions on or off in Find (also in the palette) |
| Ctrl+G | Go to line |
| Ctrl+/ | Comment or uncomment the lines. If every line is a comment, Zein removes the marks. Otherwise it adds them |
| Ctrl+] | Go to the matching bracket. The two brackets of a pair show in bold when the cursor is at one |
| Ctrl+O / Ctrl+Shift+O | Go back to the place before a jump (definition, go to line, file finder, project search) / go forward again |
| F12 | Go to definition (language server) |
| Shift+F12 | Find references. A list opens: type to filter, Enter jumps |
| F6 | Rename the symbol under the cursor in all files. Files that were not open open in new tabs, unsaved |
| F7 | Format the file with the language server. One undo step. The setting `format_on_save` does it at each save |
| F4 | Show the fixes and refactorings of the server for the cursor or the selection (also the quick fixes of a problem) |
| F9 | Go to a symbol in this file (function, class...) |
| F2 | Show information about the code under the cursor |
| F5 | Run the file or project |
| Shift+F5 | Open the run targets: pick one to run it, or edit it (see below) |
| Alt+M | Read the Markdown file with [leaf](https://leaf.dipxsy.app). Save the file first |
| Ctrl+Space | Complete the word |
| F8 | Go to the next problem |
| Ctrl+N | New tab |
| Ctrl+W | Close tab (press twice if unsaved) |
| Ctrl+PageUp / Ctrl+PageDown | Previous / next tab |
| Ctrl+B | Show or hide the sidebar |
| Alt+. / Alt+, | Make the sidebar wider / narrower (or drag its border with the mouse) |
| Alt+N | New file (in the selected folder of the sidebar, or in the project folder) |
| Ctrl+E | Move focus between sidebar and editor |
| Ctrl+L / Ctrl+U (or Alt+1 / Alt+2) | Move focus to the files in the sidebar / to the editor. Ctrl+L also shows the files again if the sidebar shows Git changes. |
| Ctrl+Home / Ctrl+End (or Alt+Home / Alt+End) | Go to the start / end of the file. On a Mac keyboard, hold Fn and press Left / Right. |
| Alt+G | Show the Git changes in the sidebar, or the files again |
| Alt+Shift+G | Open the commit view (the list, the diff and the message box) |
| Ctrl+Q | Quit (press twice if unsaved) |

## Run targets

Press Shift+F5 (or click the run target in the top bar) to open the list of targets in the middle of the screen. F5 runs the target with the check mark.

| Key | Action |
|---|---|
| Up, Down | Select a target |
| Enter | Run the target and make it the target of F5 |
| `e` | Edit the target: name, command, environment variables, working folder |
| `n` | New target |
| `d` or Delete | Delete your target, or undo your change of a found target |
| Esc | Close (or go back) |

One list has three sources:

1. **Found in the project:** the open file (`python3 a.py`, `node a.js`, ...), Cargo, `package.json` scripts and `Makefile` targets.
2. **JetBrains run configurations** (CLion, RustRover, PyCharm, GoLand, WebStorm, IntelliJ): the files in `.run/` and `.idea/runConfigurations/`. The editor reads the types Cargo Command, Shell Script and Python. It skips the other types. It never changes these files.
3. **Yours:** the targets that you make and the changes that you make to a target of source 1 or 2. They are in `.zein/run.toml` in the project folder. You can commit this file.

In the command, use quotes for a word with spaces: `python3 "my script.py" --fast`. Write the environment variables as `NAME=value OTHER="a b"`. An empty working folder means the project folder.

### Many panes in a multiplexer

Use the panes of a multiplexer such as Rex or tuios to split the screen. Run `zein` in each pane. Only one pane shows the sidebar. To move the sidebar to another pane, open it there (Ctrl+B or Ctrl+L). The pane that had it closes its sidebar within one second. A file that you open from the sidebar opens in the pane that shows it.

Each pane saves its edits with a check. If another pane changed the file, the save asks you first. A pane with no unsaved edits reloads a changed file within two seconds. Only the first `zein` of a folder saves the list of open files.

### macOS: use Option as Alt

Many keys use Alt. By default, a macOS terminal types a special character for Option, for example `¡` for Option+1. Turn on "Option as Alt" (also called Meta or Esc+) in your terminal:

- Terminal.app: Settings > Profiles > Keyboard > Use Option as Meta key.
- iTerm2: Settings > Profiles > Keys > Left Option key: Esc+.
- Ghostty: `macos-option-as-alt = true`.
- kitty: `macos_option_as_alt yes`.
- WezTerm: `send_composed_key_when_left_alt_is_pressed = false`.

A search with a lower case query ignores case. A search with a capital letter matches case. To find text across lines, open Find with a selection or paste text into the Find field.

With regular expressions on, Find and replace use the [regex syntax](https://docs.rs/regex/latest/regex/#syntax). Use `$1` in the replacement for group 1. A pattern matches one line at a time, and it skips empty matches. A pattern with no capital letters ignores case.

In the sidebar: Up, Down, Home, End, PageUp and PageDown move, Enter opens a file or folder, Esc returns to the editor.

## Git: stage and commit

Press Alt+G to show the changes in the sidebar. They are in two groups: *Staged* and *Changes*. A letter shows the kind of change: `M` changed, `A` added, `D` deleted, `R` renamed, `U` new file that Git does not track yet.

| Key | Action |
|---|---|
| Up, Down | Select a file |
| Space or `s` | Stage the file, or unstage it if it is staged. You can also click the dot or the letter. |
| `a` / `u` | Stage all files / unstage all files |
| `c` or Tab | Write the commit message. Enter commits. Alt+Enter adds a line. Esc leaves the box. |
| Enter | Open the commit view |
| `g` | Open the commit graph |
| Esc | Back to the editor |

The commit view (Alt+Shift+G, or Enter in the sidebar) shows the files on the left and the diff of the selected file on the right. PageUp and PageDown scroll the diff. The **Graph** tab shows the commits of all branches. Both views also work with the mouse.

Zein does not discard changes, push or pull. Use `git` for these.

Click to place the cursor. Drag to select text. Use the wheel to scroll the pane under the pointer. To stop the scroll, press a key.

- Click a tab to switch files. Click `✕` to close the active tab. Click `+` to open a new tab.
- Right-click a tab, a file in the sidebar, or the text to open a menu of actions.
- Click `▶` to run. Click the name of the run target, or the small arrow next to it, to choose another target.
- In a Markdown file, click `Read` in the path row to read the file with `leaf`. `leaf` runs in the edit area. The tabs, the sidebar and the status bar stay on screen. While `leaf` runs, `Read` is the active side of the toggle. Click `Write`, or press `q` in `leaf`, to come back to the editor.
- Click a result to run a command or open a file. Click outside the list to close it.
- Click the file path to open the file list. Click the line number in the status bar to go to a line.
- If the window has fewer than 52 columns, the editor hides the sidebar. Press `Ctrl+E` to use it.

Some commands have no key. Find them in the palette: New folder, Switch theme, Open the tutorial, Close the pane.

## What it does

- **Editing:** undo and redo, clipboard, word movement, line commands, auto indent, bracket and quote pairs, several cursors.
- **Syntax colours:** tree-sitter for Rust, Python, JavaScript, TypeScript, JSON, TOML, Bash, Go, C, C++, Java, Ruby, Lua, YAML, HTML, CSS, Markdown and Astro. HTML also colours Vue and Svelte files, and the script and style inside HTML and Astro have their own colours. The work runs on a worker thread.
- **Language servers:** problems (underlined, with the message in the status bar), hover, go to definition and completion. Zein knows about 30 servers (Rust, Python, TypeScript, Go, C and C++, Astro, Vue, Svelte, HTML, CSS, JSON, YAML, Java, Kotlin, PHP, Ruby, Lua, Zig, C#, Swift and more) and starts the right one when you open a file. You can add any other language in the config file. It finds a server in `node_modules/.bin` of the project or on your `PATH`, and the status bar tells you how to install a missing one. Change them in the config file.
- **Git:** gutter marks show added, changed and removed lines, including unsaved edits. The sidebar shows the saved Git status.
- **Panes:** each pane has its own cursor and selection, even when two panes show the same file.
- **Start menu:** `zein` without file names shows a menu. Type to search, or type a path or a new file name and press Enter. The menu lists "Continue where you stopped" (the last session of this folder, with the cursor and scroll position), the recent folders, and the entries of the folder. Enter on a recent folder, or on a typed folder path, opens that folder as the project and restores its last session. Git marks show on the right: `●` changed, `+` new. In the "In this folder" list, `→` goes into a folder, `←` or Backspace goes to the parent, and Enter on a folder opens it as a project. Esc opens an empty editor.
- **Sidebar:** drag its border to change the width. Set the side, width and start state in the config file.
- **File safety:** saves replace the file atomically and keep its permission bits. For a symbolic link, Zein saves its target.
- **External changes:** Zein checks files when the window gets focus or when you switch tabs. It reloads clean tabs and asks before it overwrites a changed file.
- **Recovery:** Zein writes unsaved text in plain text about once a second. It stores copies under `~/.local/state/zein/recovery/`, or under `$XDG_STATE_HOME/zein/recovery/` if set. On Unix, only your user can read the copies. Zein removes a copy when you save the file or quit normally. After a crash, Zein offers to recover the text when you next start it in the same project.
- **Plugins:** Lua files add commands and react to events. See [docs/PLUGINS.md](docs/PLUGINS.md).
- **Config:** a Settings dialog (`Ctrl+K`, Settings) with the main options. Change a value with Left and Right and Zein saves it. The file has more: colours, indentation for each language, a `.zein/config.toml` for each project, and language servers. See [docs/CONFIG.md](docs/CONFIG.md).
- **Theme:** the default theme `terminal` uses only the colours of your terminal palette, so Zein follows the theme of your terminal. The themes `zein-dark` and `zein-light` have layered backgrounds (editor, sidebar, bars). See [docs/CONFIG.md](docs/CONFIG.md).

## Clipboard

Copy and cut send the text to the system clipboard with the OSC 52 terminal code. Some terminals block OSC 52 or do not support it. Ctrl+V then pastes from an internal clipboard. To paste text from other programs, use the paste key of your terminal (for example Cmd+V). The editor receives it as one paste.

## Speed

The interface times come from 8 runs of the script on macOS with Apple silicon in a 160 × 50 pseudo-terminal. The times change from run to run, so the table shows a range.
Use `python3 scripts/bench_tui.py "$PWD/target/release/zein"` to test the interface.
Use `cargo run --release -p zein-core --example bench` to test the text engine.

| What | Time |
| --- | --- |
| First visible text | 15 ms at best, 30 ms typical (small file and 4 MB file) |
| Key press to screen output | 1.5 to 2.5 ms typical (small file and 4 MB file) |
| Open a 100 MB file (core only) | 55 ms |
| Find, no match, in 100 MB | 21 ms |
| Find with a regular expression, no match, in 100 MB | about 700 ms |
| Colour 100 KB of Rust (worker thread) | 13 ms |

The release binary contains the Bubble Tea interface, the grammars and the Lua engine.

## Known limits

- Project search and regular expressions work on one line at a time. A regular expression search is much slower than the plain search in a very large file.
- Syntax colours can take longer to appear in large files. The worker parses the whole file.
- Language servers that require full sync get the whole text on each update.
- Recovery cannot include edits after the last recovery write. A recovered tab asks before it overwrites an existing file.
- Plugins are trusted code. They can use `io` and `os`.
- The editor is tested on macOS and Linux x86_64. Windows is not supported.

## Layout

- `crates/core`: text engine (`ropey`), cursor, selection, undo, find, project search, fuzzy match
- `crates/syntax`: tree-sitter colours
- `crates/lsp`: language server client
- `crates/plugin`: Lua plugin host
- `crates/tui` contains the Bubble Tea model and view in Go. Rust handles editor commands and sends the visible rows through a local socket.
- `scripts/`: end-to-end checks and speed checks
- `docs/`: config, plugins and roadmap

## Test

```sh
go test -C crates/tui ./...                  # Bubble Tea tests
cargo test                                   # Rust tests
cargo build --release
python3 -I scripts/e2e.py "$PWD/target/release/zein"    # runs the real editor in a pseudo-terminal
```

The end-to-end script needs `python3` and `git`. If you installed `gopls`, the script also checks the language server.

## More

- [Configuration](docs/CONFIG.md)
- [Plugins](docs/PLUGINS.md)
- [Roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.
