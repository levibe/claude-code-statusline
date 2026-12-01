#!/usr/bin/env bats

load 'helpers'

# A newly installed binary notes its version; statusline.sh doesn't update
# itself, so these run against the binary only, on a copy whose file age the
# tests control

setup() {
  [ -n "${STATUSLINE_BIN:-}" ] || skip "the shell script doesn't update itself"
  TEST_SID="bats-$$-${BATS_TEST_NUMBER}"
  cleanup_state "$TEST_SID"
  bin="$BATS_TEST_TMPDIR/statusline"
  cp "$STATUSLINE_BIN" "$bin"
  version=$("$bin" --version | cut -d ' ' -f 2)
}

# The fresh copy, run directly (the shim runs an old-dated one, so no note)
run_bin() {
  make_json "$@" | env CLAUDE_STATUSLINE_NO_UPDATE=1 CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=100 "$bin"
}

@test "update: shown when the binary was just installed or updated" {
  run run_bin "Opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✔ statusline $version"* ]] || false
}

@test "update: shown in soft green at the end of line 2" {
  run run_bin "Opus 4.6"
  [[ "$output" == *$'\n\033[38;5;114m✔ statusline '"$version"$'\033[0m' ]] || false
}

@test "update: still shown at 13 minutes old" {
  # touch -t has minute precision, so 13 leaves a minute of margin before 15
  touch -t "$(date -v-13M +%Y%m%d%H%M 2>/dev/null || date -d '13 minutes ago' +%Y%m%d%H%M)" "$bin"
  run run_bin "Opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✔ statusline $version"* ]] || false
}

@test "update: hidden at 16 minutes old" {
  touch -t "$(date -v-16M +%Y%m%d%H%M 2>/dev/null || date -d '16 minutes ago' +%Y%m%d%H%M)" "$bin"
  run run_bin "Opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"statusline"* ]] || false
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "update: CLAUDE_STATUSLINE_HIDE doesn't apply to it" {
  CLAUDE_STATUSLINE_HIDE=branch,diff,model,context,tpm,limits,cache,update run run_bin "Opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✔ statusline $version"* ]] || false
}
