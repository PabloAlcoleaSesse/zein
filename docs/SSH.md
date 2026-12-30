# Remote projects over SSH

Status: **in progress**. The helper program and its protocol exist (`crates/remote`). The editor does not use them yet.

## The idea

You open `user@host:/path/to/project`. Zein saves it in the list of recent projects, so it shows on the start
screen like a local project. Files open in normal tabs.

## Security

- **The connection.** Zein starts the system `ssh` program. `ssh` encrypts the connection and checks the host
  key against `known_hosts`. Zein never turns the host key check off.
- **Keys and passwords.** Zein never reads, stores or asks for a key or a password. `ssh` uses `~/.ssh/config`,
  your keys and your agent. Zein runs `ssh` with `BatchMode=yes`, so it never asks on the screen of the
  editor. Connect once with `ssh host` to accept a new host key.
- **The target.** The text `user@host:/path` goes to `ssh` and to a shell. The parser accepts only plain
  names. A host that starts with `-` is refused, because `ssh` would read it as an option. The host comes after `--`, and the path is quoted for the shell.
- **The helper.** `zein-agent` runs with your rights on the other computer. It works inside one root folder
  and refuses `..` and links that leave the folder. It checks the size of every message before it reads it.
- **The client.** The editor does not trust the helper. It checks the version, the names and the sizes.
- **The list.** The list of projects stores `user@host:/path` and nothing else. The state files have mode 0600.

## The pieces

| Piece | State |
| --- | --- |
| Protocol (`wire`): frames and blobs with size limits | done |
| Helper `zein-agent`: stat, list, read, atomic write with a change check | done |
| Client and the `Target` parser with the `ssh` arguments | done |
| Copy the helper to the other computer and start it with `ssh` | to do |
| A file-system seam in the editor (open, save, tree, create, delete, rename) | to do |
| Remote projects in the recent list and on the start screen | to do |
| Reconnect after a dropped connection | to do |
| File search and the file picker on the other computer | to do |
| Git, language servers and the terminal on the other computer | later |

## Why a helper and not `ssh host cat`

The helper gives atomic saves, a check for changes by someone else, a size limit, and a fixed root. It needs
one small binary for Linux (x86_64 and arm64). Zein copies it to `~/.cache/zein/` on the other computer.
