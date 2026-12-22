#!/bin/sh
# Install the claude-code-statusline binary for this machine from the latest
# GitHub release. Once installed, it keeps itself up to date.
#
#   curl -fsSL https://raw.githubusercontent.com/levibe/claude-code-statusline/main/install.sh | sh
#
# Env: CLAUDE_STATUSLINE_INSTALL=/path/to/binary (default ~/.claude/statusline)
#      CLAUDE_CONFIG_DIR, where Claude Code's settings.json is (default ~/.claude)

set -eu

fail() { echo "$*" >&2; exit 1; }

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) fail "No prebuilt binary for $(uname -s); use statusline.sh instead" ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) arch=aarch64 ;;
  x86_64 | amd64) arch=x86_64 ;;
  *) fail "No prebuilt binary for $(uname -m); use statusline.sh instead" ;;
esac

asset="claude-code-statusline-$os-$arch"
base="https://github.com/levibe/claude-code-statusline/releases/latest/download"
dest="${CLAUDE_STATUSLINE_INSTALL:-$HOME/.claude/statusline}"
case "$dest" in /*) ;; *) dest="$PWD/$dest" ;; esac
# The path each app should run: the one asked for, even when
# it's a link. Shortened to ~/... when it's plain; quoted whole when the shell
# would otherwise split or expand it.
case "$dest" in
  *[!A-Za-z0-9_./-]*) command="'$(printf '%s\n' "$dest" | sed "s/'/'\\\\''/g")'" ;;
  "$HOME"/*) command="~${dest#"$HOME"}" ;;
  *) command=$dest ;;
esac
# Through a symlink to the file it points at, as the self-updater does
hops=0
while [ -L "$dest" ]; do
  hops=$((hops + 1))
  [ "$hops" -le 40 ] || fail "Too many levels of symlinks at $dest"
  link=$(readlink "$dest")
  case "$link" in /*) dest=$link ;; *) dest="$(dirname "$dest")/$link" ;; esac
done
[ -d "$dest" ] && fail "$dest is a directory; set CLAUDE_STATUSLINE_INSTALL to a file path"
dir=$(dirname "$dest")
mkdir -p "$dir"

# Staged beside the destination so the final mv is a rename on the same
# filesystem: a statusline refresh never runs a half-copied binary
staged=$(mktemp "$dir/.claude-code-statusline.XXXXXX")
trap 'rm -f "$staged"' EXIT

curl -fsSL -o "$staged" "$base/$asset" \
  || fail "Couldn't download $asset from the latest release"
sums=$(curl -fsSL "$base/$asset.sha256") \
  || fail "Couldn't download $asset.sha256 from the latest release"
expected=${sums%% *}
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$staged" | cut -d ' ' -f 1)
else
  actual=$(shasum -a 256 "$staged" | cut -d ' ' -f 1)
fi
[ -n "$expected" ] && [ "$expected" = "$actual" ] || fail "Checksum mismatch for $asset"

chmod 755 "$staged"
version=$("$staged" --version) || fail "The downloaded binary doesn't run on this machine"
mv -f "$staged" "$dest"

echo "Installed $version to $dest"

# Claude Code's settings, in CLAUDE_CONFIG_DIR when that's set
settings="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json"
shown=$settings
case "$shown" in "$HOME"/*) shown="~${shown#"$HOME"}" ;; esac
json=$(printf '%s\n' "$command" | sed 's/[\\"]/\\&/g')
entry='  "statusLine": {
    "type": "command",
    "command": "'"$json"'",
    "refreshInterval": 30
  }'
if [ -f "$settings" ]; then
  printf '\n%s\n\n%s\n' "If you haven't yet, turn it on in Claude Code by adding this to $shown (replacing any statusLine entry):" "$entry"
  printf '\nIf your old command had something in front of it, like CLAUDE_STATUSLINE_HIDE=tpm, keep that.\n'
else
  printf '\nTo turn it on in Claude Code, create %s with:\n\n{\n%s\n}\n' "$shown" "$entry"
fi

# Only printed: adding it again would drop the options set for it in Codex
if command -v codex >/dev/null 2>&1; then
  printf '\n%s\n\n  %s\n' "If you haven't yet, turn it on in Codex by running this, then choosing claude-code-statusline in /statusline:" \
    "codex mcp add claude-code-statusline -- $command --codex --auto-update"
fi

# Its /statusline command would save this too, but how it takes a quoted path
# isn't documented
agy="$HOME/.gemini/antigravity-cli"
if command -v agy >/dev/null 2>&1 || [ -d "$agy" ]; then
  entry='  "statusLine": {
    "type": "command",
    "command": "'"$json"'"
  }'
  if [ -f "$agy/settings.json" ]; then
    printf '\n%s\n\n%s\n' "If you haven't yet, turn it on in Antigravity by adding this to ~/.gemini/antigravity-cli/settings.json (replacing any statusLine entry):" "$entry"
  else
    printf '\nTo turn it on in Antigravity, create ~/.gemini/antigravity-cli/settings.json with:\n\n{\n%s\n}\n' "$entry"
  fi
fi
