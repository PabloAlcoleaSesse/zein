# Changelog

All notable changes to this project are in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.1] - 2026-12-30

### Added

- **Release:** a Linux arm64 archive, and a Homebrew tap that the release workflow updates. Install with `brew install PabloAlcoleaSesse/zein/zein`.
- **Remote (not usable yet):** the helper `zein-agent` and its protocol for editing files over SSH. The editor does not use them yet. See `docs/SSH.md`.

## [0.1.0] - 2026-12-30

First release.

### Added

- **Editing:** undo and redo, several cursors (`Ctrl+D`), regular expressions in find and replace, auto indent, bracket and quote pairs, line commands and go to line (`Ctrl+G`).
- **Discovery:** one command palette (`Ctrl+K`) for every command, a fuzzy file finder (`Ctrl+P`) and project search (`Ctrl+T`).
- **Shortcuts:** `Ctrl` plus a letter for the sidebar and the editor (`Ctrl+L`, `Ctrl+U`), and `Ctrl+Home` and `Ctrl+End`. No key needs `Alt` alone, because Option does not send Alt in many macOS terminals.
- **Several panes:** use a multiplexer such as Rex or tuios. Only one pane at a time shows the sidebar for a project, and the others stay free of it. A file that you change on disk reloads by itself.
- **Run targets:** one list that joins the targets that Zein finds, the run configurations of JetBrains IDEs (`.run/*.run.xml`) and your own `.zein/run.toml`. Set arguments, environment variables, a command and a working folder for each target.
- **Settings:** a dialog with 22 options. Change a value with the arrow keys and Zein writes it to `config.toml`. New options: scroll margin, line numbers, current line, hidden files, autosave, trim spaces, final newline, completion while typing and the disk check interval.
- **Config:** indentation for each language (`[language.NAME]`) and a `.zein/config.toml` for each project. A project file cannot set a colour, a theme or a program.
- **Languages:** colours for Rust, Python, JavaScript, TypeScript, JSON, TOML, Bash, Go, C, C++, Java, Ruby, Lua, YAML, HTML, CSS, Markdown and Astro. Methods and libraries have their own colour class.
- **Language servers:** about 30 servers start by themselves from the file name. Zein finds a server in `node_modules/.bin` of the project, and tells you how to install a missing one. Add any language with `[lsp.NAME]` and `extensions`.
- **Quick commands:** comment lines (`Ctrl+/`), go to the matching bracket (`Ctrl+]`, and the pair shows in bold), and go back or forward after a jump (`Ctrl+O`, `Ctrl+Shift+O`).
- **Language server commands:** format the file (`F7`, or on save with `format_on_save`), rename a symbol in all files (`F6`), find references (`Shift+F12`), fixes and refactorings (`F4`) and go to a symbol (`F9`). Each one also has a palette command.
- **Keymap:** bind any key to any command in `keymap.toml`. The palette command "Edit the keymap file" creates it. See `docs/CONFIG.md`.
- **Clear panels:** set `tint_chrome = false` to keep the sidebar and the bars in the background of your terminal (for example a translucent window). The default is the old look.
- **Soft wrap:** set `soft_wrap = true`, or use "Soft wrap on or off" in the palette. Long lines break at spaces. The cursor, the arrow keys, Page Up, Page Down and the mouse follow the screen rows.
- **Git blame:** the palette command "Git: blame, show who changed this line" shows the author, the time and the message of the commit. With `show_blame = true`, the status bar shows it for the line of the cursor. It works for unsaved text too.
- **Markdown:** read a Markdown file with `leaf` inside the edit area, and click Write to edit it.
- **Git:** changes in the sidebar (`Alt+G`) with staging and commits, a full commit view with the diff (`Alt+Shift+G`) and a graph of all branches.
- **Interface:** tabs, a scrollbar, indent guides, icons, a status bar with the branch and the problem counts, and the `frame` option.
- **Start menu** with recent folders, folder browsing and a welcome pane. A sidebar with new files and folders.
- **Safety:** atomic saves, detection of changes on disk, and recovery of unsaved text after a crash.
- **Plugins** in Lua. See `docs/PLUGINS.md`.

### Changed

- The interface uses Bubble Tea (Go) and not `ratatui`. Building Zein needs Go 1.26 or newer.
- A key press needs 1.5 to 2.5 ms to reach the screen, and the first frame needs about 30 ms. The `ratatui` version needed about 1 ms and 15 ms.

### Security

- Git runs with `--no-optional-locks`, without `fsmonitor` and without external diff programs. A repository config cannot start a program.
- State files and the language server log are private to your user (mode 0600).
