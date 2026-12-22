#!/bin/sh
# Install the claude-code-statusline binary for this machine from the latest
# GitHub release. Once installed, it keeps itself up to date.
#
#   curl -fsSL https://raw.githubusercontent.com/levibe/claude-code-statusline/main/install.sh | sh
#
# Add -s -- --codex or -s -- --both to sh to register the Codex provider.
# Env: CLAUDE_STATUSLINE_INSTALL=/path/to/binary
#      CLAUDE_CONFIG_DIR, where Claude Code's settings.json is (default ~/.claude)

set -eu

fail() { echo "$*" >&2; exit 1; }

usage='Usage: sh install.sh [--codex | --both]
  no option  Claude Code (~/.claude/statusline)
  --codex    Codex CLI (~/.local/bin/statusline)
  --both     Both apps, one binary (~/.local/bin/statusline)'
[ "$#" -le 1 ] || fail "$usage"
mode=${1:-}
case "$mode" in
  '') default="$HOME/.claude/statusline" ;;
  --codex|--both)
    command -v codex >/dev/null 2>&1 || fail "Install the Codex CLI first."
    default="$HOME/.local/bin/statusline" ;;
  -h|--help) printf '%s\n' "$usage"; exit 0 ;;
  *) fail "$usage" ;;
esac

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
dest="${CLAUDE_STATUSLINE_INSTALL:-$default}"
case "$dest" in /*) ;; *) dest="$PWD/$dest" ;; esac
installed=$dest
server=claude-code-statusline
check_registration() {
  register=no
  # Codex can warn on stderr, so read its answer and its errors apart.
  errors=$(mktemp) || fail "Couldn't create a temporary file."
  if current=$(codex mcp get "$server" 2>"$errors"); then found=yes; else found=no; fi
  error=$(cat "$errors")
  rm -f "$errors"
  # Re-adding a server drops its configured environment and other settings.
  if [ "$found" = yes ]; then
    conflict="Codex already has a different $server entry. Keep it, or run 'codex mcp remove $server' and reinstall with CLAUDE_STATUSLINE_INSTALL=\"$installed\"."
    disabled=no
    case "$current" in "$server (disabled)" | "$server (disabled: "*) disabled=yes ;; esac
    if [ "$disabled" = yes ]; then
      # Only the JSON output includes the command for a disabled entry.
      command -v jq >/dev/null 2>&1 ||
        fail "Enable $server in Codex or install jq to check its path before reinstalling."
      entry=$(codex mcp get "$server" --json) || fail "Couldn't check the disabled $server entry."
      printf '%s\n' "$entry" | jq -e --arg path "$installed" '
        .transport | .type == "stdio" and .command == $path and .args == ["--codex", "--auto-update"]
      ' >/dev/null || fail "$conflict"
      register=disabled
    else
      path=$(printf '%s\n' "$current" | sed -n 's/^  command: //p')
      args=$(printf '%s\n' "$current" | sed -n 's/^  args: //p')
      [ "$path" = "$installed" ] && [ "$args" = "--codex --auto-update" ] || fail "$conflict"
    fi
  else
    # Missing entries and configuration errors both exit with status 1.
    case "$error" in
      *"No MCP server named '$server'"*) ;;
      *)
        printf '%s\n' "$error" >&2
        fail "Couldn't check the Codex registration. Fix the Codex error and retry." ;;
    esac
    register=yes
    if [ -z "${CLAUDE_STATUSLINE_INSTALL:-}" ] && { [ -e "$dest" ] || [ -L "$dest" ]; }; then
      fail "$dest already exists. Set CLAUDE_STATUSLINE_INSTALL to choose the file to install or replace."
    fi
  fi
}
register=no
if [ -n "$mode" ]; then
  check_registration
fi
# The path settings.json should run: the one asked for, even when it's a
# link. Shortened to ~/... when it's plain; quoted whole when the shell would
# otherwise split or expand it.
case "$dest" in
  *[!A-Za-z0-9_./-]*)
    # Quote for the shell first, then escape the command for JSON.
    command=$(printf '%s\n' "$dest" | sed "s/'/'\\\\''/g")
    command=$(printf "'%s'\n" "$command" | sed 's/\\/\\\\/g; s/"/\\"/g') ;;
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
previous=$staged.previous
# yes from just before the binary is replaced until Codex has registered it
pending=no
# Put back what was at $dest. Left alone, a fresh binary without a
# registration would make the next run refuse to replace it.
rollback() {
  pending=no
  if [ -e "$previous" ]; then
    mv -f "$previous" "$dest" || {
      echo "Couldn't restore $dest. The previous file is at $previous." >&2
      previous=
    }
  else
    rm -f "$dest"
  fi
}
# Codex can save the registration and then fail or be interrupted. Prints yes,
# no, or unknown when Codex can't say.
registered() {
  if saved=$(codex mcp get "$server" </dev/null 2>&1); then
    if printf '%s\n' "$saved" | grep -Fqx "  command: $installed"; then echo yes; else echo no; fi
  else
    case "$saved" in
      *"No MCP server named '$server'"*) echo no ;;
      *) echo unknown ;;
    esac
  fi
}
cleanup() {
  trap '' HUP INT TERM
  if [ "$pending" = yes ] && [ "$(registered)" = no ]; then rollback; fi
  rm -f "$staged"
  if [ -n "$previous" ]; then rm -f "$previous"; fi
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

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
if [ -n "$mode" ]; then
  # main can have the new installer before the first compatible release.
  tools=$(printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' |
    CLAUDE_STATUSLINE_NO_UPDATE=1 "$staged" --codex 2>/dev/null) || tools=
  case "$tools" in
    *'"type":"statusline"'*) ;;
    *) fail "$version doesn't provide a Codex status line. Wait for a compatible release." ;;
  esac
fi
# A user may have configured the provider while the download was running.
if [ "$register" = yes ]; then
  check_registration
fi

# Keep the previous inode until Codex accepts the new registration.
if [ "$register" = yes ]; then
  if [ -e "$dest" ]; then
    # Not every filesystem has hard links
    ln "$dest" "$previous" 2>/dev/null || cp -p "$dest" "$previous" ||
      fail "Couldn't back up $dest."
  fi
  pending=yes
fi
if ! mv -f "$staged" "$dest"; then
  pending=no
  fail "Couldn't install to $dest."
fi
if [ "$register" = yes ]; then
  if ! codex mcp add "$server" -- "$installed" --codex --auto-update </dev/null; then
    case "$(registered)" in
      no)
        rollback
        fail "Couldn't register the binary with Codex. Fix the Codex error and retry." ;;
      unknown)
        # Deleting a binary Codex may point at would break its statusline
        pending=no
        fail "Installed $dest, but couldn't check that Codex registered it. Fix the Codex error, then run 'codex mcp get $server'. If it's missing, run 'codex mcp add $server -- \"$installed\" --codex --auto-update'." ;;
    esac
  fi
  pending=no
fi

echo "Installed $version to $dest"

if [ -n "$mode" ]; then
  if [ "$register" = disabled ]; then
    printf '\n%s is still disabled. Enable it in Codex before using /statusline.\n' "$server"
  else
    printf '\nRestart Codex and select %s in /statusline.\n' "$server"
  fi
  [ "$mode" = --both ] || exit 0
fi

# Claude Code's settings, in CLAUDE_CONFIG_DIR when that's set
settings="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json"
shown=$settings
case "$shown" in "$HOME"/*) shown="~${shown#"$HOME"}" ;; esac
entry='  "statusLine": {
    "type": "command",
    "command": "'"$command"'",
    "refreshInterval": 30
  }'
if [ -f "$settings" ]; then
  printf '\n%s\n\n%s\n' "If you haven't yet, turn it on by adding this to $shown (replacing any statusLine entry):" "$entry"
  printf '\nIf your old command had something in front of it, like CLAUDE_STATUSLINE_HIDE=tpm, keep that.\n'
else
  printf '\nTo turn it on, create %s with:\n\n{\n%s\n}\n' "$shown" "$entry"
fi
