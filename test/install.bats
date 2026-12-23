#!/usr/bin/env bats

# Serve the real binary and its checksum locally. No network, personal config
# files or installed Codex CLI are needed.
setup() {
  [ -n "${STATUSLINE_BIN:-}" ] || skip "installer uses the binary"
  export HOME="$BATS_TEST_TMPDIR/home"
  bin="$BATS_TEST_TMPDIR/bin"
  export ASSET="$(cd "$(dirname "$STATUSLINE_BIN")" && pwd)/$(basename "$STATUSLINE_BIN")"
  unset CLAUDE_STATUSLINE_INSTALL CLAUDE_CONFIG_DIR BAD_CHECKSUM
  installer="$BATS_TEST_DIRNAME/../install.sh"
  mkdir -p "$HOME" "$bin"
  cat > "$bin/curl" <<'SH'
#!/bin/sh
set -eu
# The last argument is the URL: only the latest release's own files
for url; do :; done
case "$url" in
  https://github.com/levibe/statusline/releases/latest/download/claude-code-statusline-*) ;;
  *) echo "unexpected URL: $url" >&2; exit 1 ;;
esac
case "$2" in
  -o) cp "$ASSET" "$3" ;;
  *.sha256)
    if [ -n "${BAD_CHECKSUM:-}" ]; then echo bad
    elif command -v sha256sum >/dev/null; then sha256sum "$ASSET"
    else shasum -a 256 "$ASSET"; fi ;;
  *) exit 1 ;;
esac
SH
  # Records what it's run with
  printf '#!/bin/sh\nprintf "%%s\\n" "$@" > "$HOME/codex-args"\n' > "$bin/codex"
  chmod +x "$bin/"*
  export PATH="$bin:/usr/bin:/bin:/usr/sbin:/sbin"
}

@test "install: installs for Claude Code and prints its settings" {
  rm "$bin/codex"
  if command -v codex >/dev/null; then skip "Codex is in a system folder"; fi
  run sh "$installer"
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$HOME/.claude/statusline"
  [[ "$output" == *'"command": "~/.claude/statusline"'* ]] || false
  [[ "$output" != *Codex* ]] || false
}

@test "install: with Codex on the machine, prints its command without running it" {
  run sh "$installer"
  [ "$status" -eq 0 ]
  [ ! -e "$HOME/codex-args" ]
  sh -c "$(printf '%s\n' "$output" | grep '^  codex mcp add ')"
  [ "$(cat "$HOME/codex-args")" = "$(printf '%s\n' mcp add claude-code-statusline -- "$HOME/.claude/statusline" --codex --auto-update)" ]
}

@test "install: keeps a custom symlink, and both commands work with quotes and spaces" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/our team's statusline"
  ln -s actual "$CLAUDE_STATUSLINE_INSTALL"
  run sh "$installer"
  [ "$status" -eq 0 ]
  [ -L "$CLAUDE_STATUSLINE_INSTALL" ]
  cmp "$ASSET" "$HOME/actual"
  local command
  command=$(printf '%s\n' "$output" | sed -n '/^{$/,/^}$/p' | jq -er '.statusLine.command')
  [ "$(sh -c "$command --version")" = "$("$ASSET" --version)" ]
  sh -c "$(printf '%s\n' "$output" | grep '^  codex mcp add ')"
  grep -Fx "$CLAUDE_STATUSLINE_INSTALL" "$HOME/codex-args"
}

@test "install: a bad checksum never replaces a binary" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/old" BAD_CHECKSUM=1
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  run sh "$installer"
  [ "$status" -ne 0 ]
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
}

@test "install: with Antigravity on the machine, prints its settings without changing them" {
  run sh "$installer"
  [ "$status" -eq 0 ]
  [[ "$output" != *Antigravity* ]] || false

  # Installed but never opened
  printf '#!/bin/sh\n' > "$bin/agy"
  chmod +x "$bin/agy"
  run sh "$installer"
  [[ "$output" == *Antigravity* ]] || false
  rm "$bin/agy"

  export CLAUDE_STATUSLINE_INSTALL="$HOME/our team's statusline"
  local settings="$HOME/.gemini/antigravity-cli/settings.json" command
  mkdir -p "$(dirname "$settings")"
  run sh "$installer"
  [ "$status" -eq 0 ]
  [ ! -e "$settings" ]
  # No settings yet: a whole file to create
  command=$(printf '%s\n' "$output" | sed -n '/Antigravity/,$p' | sed 1d | jq -er '.statusLine.command')
  [ "$(sh -c "$command --version")" = "$("$ASSET" --version)" ]

  echo '{"colorScheme":"x"}' > "$settings"
  run sh "$installer"
  [ "$status" -eq 0 ]
  [ "$(cat "$settings")" = '{"colorScheme":"x"}' ]
  # Only the entry to add
  command=$({ echo '{'; printf '%s\n' "$output" | sed -n '/Antigravity/,$p' | sed 1d; echo '}'; } | jq -er '.statusLine.command')
  [ "$(sh -c "$command --version")" = "$("$ASSET" --version)" ]
}
