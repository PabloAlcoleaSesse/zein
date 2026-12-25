#!/usr/bin/env bash
# Install the current source as `zein`. Delete the old version first.
set -euo pipefail

cd "$(dirname "$0")/.."

# Remove the old binary. Ignore the error if no version is installed.
cargo uninstall zein-tui 2>/dev/null || true

cargo install --path crates/tui --locked
echo "Installed: $(command -v zein)"
