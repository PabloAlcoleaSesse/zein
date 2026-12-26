#!/usr/bin/env bash
# Install Zein as `zein`. Delete the old version first.
#
#   scripts/install.sh          install the source of this folder
#   scripts/install.sh <ref>    install a branch or a commit from a temporary copy
set -euo pipefail

cd "$(dirname "$0")/.."

src=$PWD
if [ $# -ge 1 ]; then
    tmp=$(mktemp -d)
    trap 'git worktree remove --force "$tmp/src" 2>/dev/null || true; rm -rf "$tmp"' EXIT
    git worktree add --detach "$tmp/src" "$1" >/dev/null
    src=$tmp/src
fi

# Say what is installed. The folder may be on another branch than you think.
dirty=""
[ -z "$(git -C "$src" status --porcelain --untracked-files=no)" ] || dirty=" (with uncommitted changes)"
echo "Installing ${1:-$(git rev-parse --abbrev-ref HEAD)} at $(git -C "$src" rev-parse --short HEAD)$dirty"

# Remove the old binary. Ignore the error if no version is installed.
cargo uninstall zein-tui 2>/dev/null || true

cargo install --path "$src/crates/tui" --locked
echo "Installed: $(command -v zein)"
