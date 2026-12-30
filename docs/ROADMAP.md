# Roadmap

Goal: a very fast terminal editor for people who do not want to learn Vim commands. It is like Zed, but in the terminal.

Rules for all phases:

- Keep the editor modeless. Do not add modes.
- Keep every feature easy to find. Each command appears in the command palette with its key.
- Keep the editor fast. A change that makes the benchmarks worse needs a reason. Measure with `scripts/bench_tui.py` and the `bench` examples.

## Done

- [x] **Phase 1, core:** undo and redo, clipboard (OSC 52 and bracketed paste), select all, word movement and delete, line edits, find and replace, go to line, benchmarks.
- [x] **Phase 2, discovery:** one command table, command palette (Ctrl+K, F1), fuzzy file finder (Ctrl+P), status bar hints, help through the palette.
- [x] **Phase 3, code:** tree-sitter colours on a worker thread, auto indent, bracket and quote pairs, language server client (problems, hover, definition, completion), git marks in the gutter and the sidebar.
- [x] **Phase 4, workspace:** split panes, project search (Ctrl+T), config file and themes, session restore, Lua plugins.
- [x] **Phase 5, release:** documentation, first-start tutorial, CI in `.github/workflows` (tests on Linux and macOS, `cargo deny`, Go checks), end-to-end checks in `scripts/`.
- [x] Split the editor window into modules for overlays, drawing and key handling.
- [x] Add a cursor for each pane, Git marks that follow edits and find across line breaks.
- [x] Send text ranges to language servers that support incremental sync.
- [x] Use screen columns for tabs and wide text. Keep CRLF line endings during edits.
- [x] Save files atomically, detect changes on disk, and offer unsaved text after a crash.
- [x] Regular expressions in find and replace (Alt+R).
- [x] Default theme from the terminal palette. Select next match and several cursors (Ctrl+D).
- [x] Start menu with recent folders and Git marks, `zein <folder>`, new files and folders, a sidebar that you can resize and put on the right.
- [x] Git: changes in the sidebar, a full commit view with the diff, staging, commits and a commit graph.
- [x] Several panes through a multiplexer (Rex, tuios), one universal run-target list, themes for methods and libraries, a Settings dialog, and language servers for about 30 languages.
- [x] Move the interface to Bubble Tea (Go). Rust sends a snapshot and Go draws it. Add the soft active tab, the sidebar header chip, soft layers, smooth corners and the `frame` option.
- [x] A Homebrew tap (`PabloAlcoleaSesse/homebrew-zein`) that the release workflow updates, and Linux arm64 archives.
- [x] Language server commands (format, rename, references, code actions, symbols), a keymap file, Git blame, soft wrap and the `tint_chrome` option.

## Todo

- [ ] Detect run targets by themselves for more project types (Go, Java, Gradle, Maven, CMake, Python).
- [ ] IDE features for languages, like CLion or IntelliJ: templates to make a class, a Java class with its package, and project wizards.
- [ ] SSH: open and edit files on a remote machine.

## Ideas for next

- [ ] Signed and notarized macOS binaries.
- [ ] Incremental parsing for large files.
- [ ] Signature help from the language server.
- [ ] Show the Git blame for the current line.
- [ ] Windows support.
- [ ] Colours for more languages (PHP, Kotlin, Swift, Zig, C#) and a real Vue and Svelte grammar.
