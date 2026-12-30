# Sourced by the tapes, in a hidden step. It keeps the real config, the recent projects and the user name of
# the person who records out of the media. ZEIN_DEMO is the folder of setup-demo.sh.
# The tool folders keep the place that they have now, before HOME moves.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
if command -v go >/dev/null; then
  export GOPATH="$(go env GOPATH)" GOCACHE="$(go env GOCACHE)" GOMODCACHE="$(go env GOMODCACHE)"
fi
export HOME="$(dirname "$ZEIN_DEMO")" USER=ada LOGNAME=ada
export XDG_CONFIG_HOME="$ZEIN_DEMO/.config" XDG_STATE_HOME="$ZEIN_DEMO/.state"
rm -rf "$XDG_STATE_HOME"
mkdir -p "$XDG_CONFIG_HOME/zein" "$XDG_STATE_HOME"
printf 'name = "Ada"\ntheme = "%s"\nicons = true\ntint_chrome = %s\n' "${ZEIN_THEME:-zein-dark}" "${ZEIN_TINT:-true}" > "$XDG_CONFIG_HOME/zein/config.toml"
export PS1='$ ' PATH="$ZEIN_BIN:$PATH"
cd "$ZEIN_DEMO"
clear
