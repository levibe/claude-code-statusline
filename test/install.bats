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
  -o)
    cp "$ASSET" "$3"
    if [ -f "$CODEX_HOME/during-download" ]; then
      cp "$CODEX_HOME/during-download" "$CODEX_HOME/registered"
    fi ;;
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
    if [ -f "$CODEX_HOME/warning" ]; then echo 'warning: a deprecated setting' >&2; fi
    if [ -f "$CODEX_HOME/lookup-error" ]; then
      echo 'failed to load configuration' >&2
      exit 1
    fi
    if [ ! -f "$CODEX_HOME/registered" ]; then
      echo "Error: No MCP server named '$3' found." >&2
      exit 1
    fi
    if [ "${4:-}" = --json ]; then cat "$CODEX_HOME/entry.json"
    else cat "$CODEX_HOME/registered"; fi ;;
  add)
    [ "$#" = 7 ] && [ "$4" = -- ] && [ -x "$5" ] &&
      [ "$6" = --codex ] && [ "$7" = --auto-update ] || exit 2
    echo add >> "$CODEX_HOME/calls"
    [ ! -f "$CODEX_HOME/add-error" ] || exit 1
    # Stop the installer before or after the registration is saved
    if [ -f "$CODEX_HOME/stop-before-add" ]; then kill -TERM "$PPID"; exit 0; fi
    if [ -f "$CODEX_HOME/stop-after-add" ]; then kill -TERM "$PPID"; fi
    printf '  command: %s\n  args: %s %s\n' "$5" "$6" "$7" > "$CODEX_HOME/registered"
    if [ -f "$CODEX_HOME/break-after-add" ]; then touch "$CODEX_HOME/lookup-error"; exit 1; fi
    [ ! -f "$CODEX_HOME/fail-after-add" ] || exit 1 ;;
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
  echo 'claude-code-statusline (disabled: by policy)' > "$CODEX_HOME/registered"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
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

@test "install: a conflict's advice works with the binary already there" {
  mkdir -p "$(dirname "$shared")"
  echo original > "$shared"
  printf '  command: %s\n  args: --codex\n' "$shared" > "$CODEX_HOME/registered"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [[ "$output" == *"CLAUDE_STATUSLINE_INSTALL=\"$shared\""* ]] || false
  rm "$CODEX_HOME/registered"
  CLAUDE_STATUSLINE_INSTALL="$shared" run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
}

@test "install: a filesystem without hard links still gets a backup" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/.claude/statusline"
  mkdir -p "$HOME/.claude"
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  printf '#!/bin/sh\nexit 1\n' > "$BATS_TEST_TMPDIR/bin/ln"
  chmod +x "$BATS_TEST_TMPDIR/bin/ln"
  touch "$CODEX_HOME/add-error"
  run sh "$installer" --both
  [ "$status" -ne 0 ]
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
  rm "$CODEX_HOME/add-error"
  run sh "$installer" --both
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$CLAUDE_STATUSLINE_INSTALL"
}

@test "install: a lookup error preserves the binary and existing Codex options" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/custom"
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  echo '  env: CLAUDE_STATUSLINE_SHOW=session' > "$CODEX_HOME/registered"
  touch "$CODEX_HOME/lookup-error"
  run sh "$installer" --both
  [ "$status" -ne 0 ]
  [[ "$output" == *"failed to load configuration"* ]] || false
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
  grep -Fx '  env: CLAUDE_STATUSLINE_SHOW=session' "$CODEX_HOME/registered"
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: a lookup error leaves a fresh install untouched" {
  touch "$CODEX_HOME/lookup-error"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [ ! -e "$shared" ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: a provider added during download is left alone" {
  printf '  command: /other\n  args: --codex\n' > "$CODEX_HOME/during-download"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  cmp "$CODEX_HOME/during-download" "$CODEX_HOME/registered"
  [ ! -e "$shared" ]
  [ ! -e "$CODEX_HOME/calls" ]
}

@test "install: failed registration allows a normal retry" {
  touch "$CODEX_HOME/add-error"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  [ ! -e "$shared" ]
  rm "$CODEX_HOME/add-error"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
  grep -Fx "  command: $shared" "$CODEX_HOME/registered"
}

@test "install: stopped before registration, it undoes the install and allows a retry" {
  touch "$CODEX_HOME/stop-before-add"
  run sh "$installer" --codex
  [ "$status" -eq 143 ]
  [ -z "$(ls -A "$(dirname "$shared")")" ]
  rm "$CODEX_HOME/stop-before-add"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
}

@test "install: stopped before registration, it restores an existing binary" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/.claude/statusline"
  mkdir -p "$HOME/.claude"
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  touch "$CODEX_HOME/stop-before-add"
  run sh "$installer" --both
  [ "$status" -eq 143 ]
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
  [ "$(ls -A "$HOME/.claude")" = statusline ]
}

@test "install: stopped after registration, it keeps the registered binary" {
  touch "$CODEX_HOME/stop-after-add"
  run sh "$installer" --codex
  [ "$status" -eq 143 ]
  cmp "$ASSET" "$shared"
  grep -Fx "  command: $shared" "$CODEX_HOME/registered"
  [ "$(ls -A "$(dirname "$shared")")" = statusline ]
}

@test "install: Codex failing after it saved the registration keeps the binary" {
  touch "$CODEX_HOME/fail-after-add"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  cmp "$ASSET" "$shared"
}

@test "install: if Codex can't say whether it registered, keep the binary and explain" {
  touch "$CODEX_HOME/break-after-add"
  run sh "$installer" --codex
  [ "$status" -ne 0 ]
  cmp "$ASSET" "$shared"
  [[ "$output" == *"codex mcp get claude-code-statusline"* ]] || false
  [ "$(ls -A "$(dirname "$shared")")" = statusline ]
}

@test "install: failed registration restores an existing Claude binary" {
  export CLAUDE_STATUSLINE_INSTALL="$HOME/.claude/statusline"
  mkdir -p "$HOME/.claude"
  echo original > "$CLAUDE_STATUSLINE_INSTALL"
  chmod +x "$CLAUDE_STATUSLINE_INSTALL"
  touch "$CODEX_HOME/add-error"
  run sh "$installer" --both
  [ "$status" -ne 0 ]
  [ -x "$CLAUDE_STATUSLINE_INSTALL" ]
  [ "$(cat "$CLAUDE_STATUSLINE_INSTALL")" = original ]
  [ ! -e "$CODEX_HOME/registered" ]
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

@test "install: Codex warnings on stderr don't block registration or reinstall" {
  touch "$CODEX_HOME/warning"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  grep -Fx "  command: $shared" "$CODEX_HOME/registered"
  run sh "$installer" --codex
  [ "$status" -eq 0 ]
  [ "$(grep -c add "$CODEX_HOME/calls")" -eq 1 ]
}
