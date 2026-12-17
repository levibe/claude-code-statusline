#!/usr/bin/env bats

# Serve the real binary and its checksum locally. No network, personal config
# files or installed Codex CLI are needed.
setup() {
  [ -n "${STATUSLINE_BIN:-}" ] || skip "installer uses the binary"
  export HOME="$BATS_TEST_TMPDIR/home" CODEX_HOME="$BATS_TEST_TMPDIR/codex"
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  export ASSET="$(cd "$(dirname "$STATUSLINE_BIN")" && pwd)/$(basename "$STATUSLINE_BIN")"
  unset CLAUDE_STATUSLINE_INSTALL CLAUDE_CONFIG_DIR
  installer="$BATS_TEST_DIRNAME/../install.sh"
  shared="$HOME/.local/bin/statusline"
  mkdir -p "$HOME" "$BATS_TEST_TMPDIR/bin" "$CODEX_HOME"
  cat > "$BATS_TEST_TMPDIR/bin/curl" <<'SH'
#!/bin/sh
set -eu
case "$2" in
  -o) cp "$ASSET" "$3" ;;
  *.sha256)
    if [ -n "${BAD_CHECKSUM:-}" ]; then echo bad
    elif command -v sha256sum >/dev/null; then sha256sum "$ASSET"
    else shasum -a 256 "$ASSET"; fi ;;
  *) exit 1 ;;
esac
SH
  cat > "$BATS_TEST_TMPDIR/bin/codex" <<'SH'
#!/bin/sh
set -eu
[ "$1" = mcp ] && [ "$3" = claude-code-statusline ] || exit 1
case "$2" in
  get)
    if [ "${4:-}" = --json ]; then cat "$CODEX_HOME/entry.json"
    else cat "$CODEX_HOME/registered"; fi ;;
  add)
    [ "$#" = 7 ] && [ "$4" = -- ] && [ -x "$5" ] &&
      [ "$6" = --codex ] && [ "$7" = --auto-update ] || exit 2
    echo add >> "$CODEX_HOME/calls"
    printf '  command: %s\n  args: %s %s\n' "$5" "$6" "$7" > "$CODEX_HOME/registered"
    ;;
  *) exit 1 ;;
esac
SH
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
}

@test "install: no options keeps Claude's path and prints settings" {
  run sh "$installer"
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$HOME/.claude/statusline"
  [[ "$output" == *'"command": "~/.claude/statusline"'* ]] || false
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: Codex only registers an absolute path, without Claude settings" {
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
  grep -Fx "  command: $shared" "$CODEX_HOME/registered"
  [[ "$output" == *"/statusline"* && "$output" != *"settings.json"* ]] || false
  [ ! -e "$HOME/.claude" ]
}

@test "install: both share one binary and reinstall keeps existing Codex settings" {
  run sh "$installer" --both
  [ "$status" -eq 0 ]
  [[ "$output" == *'"command": "~/.local/bin/statusline"'* ]] || false
  [ ! -e "$HOME/.claude/statusline" ]
  grep -Fx "  command: $shared" "$CODEX_HOME/registered"
  run sh "$installer" --both
  [ "$status" -eq 0 ]
  [ "$(cat "$CODEX_HOME/calls")" = add ]
}

@test "install: reinstall keeps a disabled Codex entry and checks its path" {
  echo 'claude-code-statusline (disabled)' > "$CODEX_HOME/registered"
  jq -n --arg path "$shared" '{enabled:false,transport:{type:"stdio",command:$path,args:["--codex","--auto-update"]}}' > "$CODEX_HOME/entry.json"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
  [[ "$output" == *"still disabled"* ]] || false
  export CLAUDE_STATUSLINE_INSTALL="$HOME/other"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [ ! -e "$HOME/other" ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: both keep a custom symlink and quote a path with spaces" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/our team's statusline"
  ln -s actual "$CLAUDE_STATUSLINE_INSTALL"
  run sh "$installer" --both
  [ "$status" -eq 0 ]
  [ -L "$CLAUDE_STATUSLINE_INSTALL" ]
  cmp "$ASSET" "$HOME/actual"
  grep -Fx "  command: $CLAUDE_STATUSLINE_INSTALL" "$CODEX_HOME/registered"
  local command
  command=$(printf '%s\n' "$output" | sed -n '/^{$/,$p' | jq -er '.statusLine.command')
  [ "$(sh -c "$command --version")" = "$("$ASSET" --version)" ]
}

@test "install: conflicting Codex registration is left alone" {
  printf '  command: /other\n  args: --codex\n' > "$CODEX_HOME/registered"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [ ! -e "$shared" ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: bad checksum never replaces a binary or registers a server" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/old" BAD_CHECKSUM=1
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  run sh "$installer" --both
  [ "$status" -ne 0 ]
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: older releases without Codex support cannot replace a working install" {
  export ASSET="$BATS_TEST_TMPDIR/old"
  printf '%s\n' '#!/bin/sh' '[ "$1" = --version ] || exit 2' 'echo old' > "$ASSET"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [[ "$output" == *'compatible release'* ]] || false
  [ ! -e "$shared" ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: reject unknown or conflicting options before installing" {
  run sh "$installer" --wrong
  [ "$status" -ne 0 ]
  run sh "$installer" --both --codex
  [ "$status" -ne 0 ]
  [ ! -e "$shared" ]
  [ ! -e "$HOME/.claude/statusline" ]
}

@test "install: protect an unrelated statusline at the default shared path" {
  mkdir -p "$(dirname "$shared")"
  echo original > "$shared"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [ "$(cat "$shared")" = original ]
  [ ! -e "$CODEX_HOME/calls" ]
}
