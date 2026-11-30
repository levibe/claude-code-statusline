#!/bin/sh
# Install the claude-code-statusline binary for this machine from the latest
# GitHub release. Once installed, it keeps itself up to date.
#
#   curl -fsSL https://raw.githubusercontent.com/levibe/claude-code-statusline/main/install.sh | sh
#
# Env: CLAUDE_STATUSLINE_INSTALL=/path/to/binary (default ~/.claude/statusline)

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
