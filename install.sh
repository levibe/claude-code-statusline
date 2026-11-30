#!/bin/sh
# Install the claude-code-statusline binary for this machine from the latest
# GitHub release. Once installed, it keeps itself up to date.
#
#   curl -fsSL https://raw.githubusercontent.com/levibe/claude-code-statusline/main/install.sh | sh
#
# Env: CLAUDE_STATUSLINE_INSTALL=/path/to/binary (default ~/.claude/statusline)

set -eu

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) echo "No prebuilt binary for $(uname -s); use statusline.sh instead" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) arch=aarch64 ;;
  x86_64 | amd64) arch=x86_64 ;;
  *) echo "No prebuilt binary for $(uname -m); use statusline.sh instead" >&2; exit 1 ;;
esac

asset="claude-code-statusline-$os-$arch"
base="https://github.com/levibe/claude-code-statusline/releases/latest/download"
dest="${CLAUDE_STATUSLINE_INSTALL:-$HOME/.claude/statusline}"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

curl -fsSL -o "$tmp/$asset" "$base/$asset"
curl -fsSL -o "$tmp/$asset.sha256" "$base/$asset.sha256"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$tmp" && sha256sum -c "$asset.sha256" >/dev/null)
else
  (cd "$tmp" && shasum -a 256 -c "$asset.sha256" >/dev/null)
fi
chmod 755 "$tmp/$asset"
mkdir -p "$(dirname "$dest")"
mv "$tmp/$asset" "$dest"

echo "Installed $("$dest" --version) to $dest"
