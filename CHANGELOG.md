# Changelog

All notable changes to this project are in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- The interface uses Bubble Tea (Go) and not `ratatui`. Building Zein needs Go 1.26 or newer.
- A key press needs 1.5 to 2.5 ms to reach the screen, and the first frame needs about 30 ms. The `ratatui` version needed about 1 ms and 15 ms.

### Added

- Git changes in the sidebar (Alt+G), with the staged and the unstaged files. Select a file and press Space to stage or unstage it. Write a message and press Enter to commit.
- A full commit view (Alt+Shift+G) with the diff of the selected file, and a graph of the commits of all branches. The palette has commands for both.
- On terminals that support graphics, Zein draws small, smooth curves on the active tab and the sidebar header.
- If the theme has no tab colour, the active tab uses the line colour or the selection colour.
- Click the project name in the sidebar to focus the file list. If the sidebar has its own background, Zein hides the divider.
- The path below the tabs starts where the text starts.
- The `frame = true` option draws separate frames around the sidebar and the editor. You can also select **Frame** in Settings.

- Start menu with recent folders, folder browsing and a welcome pane.
- File sidebar with new files and new folders.
- Top bar, run targets, icons, tabs, scrollbar and indent guides.
- Status bar with the Git branch and the problem counts.
- Multi-cursor editing. `Ctrl+D` selects the next match.
- Regular expressions in find and replace.
