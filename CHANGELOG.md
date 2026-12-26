# Changelog

All notable changes to this project are in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- The interface uses Bubble Tea (Go) and not `ratatui`. Building Zein needs Go 1.26 or newer.
- A key press needs 1.5 to 2.5 ms to reach the screen, and the first frame needs about 30 ms. The `ratatui` version needed about 1 ms and 15 ms.

### Added

- A filled active tab with soft edges (it uses the line colour or the selection colour when the theme has no tab colour), a dim `files` group label in the sidebar, and no divider line when the sidebar has its own background.
- The sidebar header is a chip of its own, with a margin at each end. The path line under the tabs starts where the text starts.
- The option `frame = true` draws a rounded line around the editor. The sidebar stays outside. It is also in Settings.

- Start menu with recent folders, folder browsing and a welcome pane.
- File sidebar with new files and new folders.
- Top bar, run targets, icons, tabs, scrollbar and indent guides.
- Status bar with the Git branch and the problem counts.
- Multi-cursor editing. `Ctrl+D` selects the next match.
- Regular expressions in find and replace.
