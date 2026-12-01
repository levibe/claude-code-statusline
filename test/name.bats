#!/usr/bin/env bats

load 'helpers'

@test "name: off by default, even with a matching registry" {
  make_registry "$TEST_SID" extension-69
  run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: SHOW tolerates spaces and ignores unknown names" {
  make_registry "$TEST_SID" extension-69
  CLAUDE_STATUSLINE_SHOW="nope, session" run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_SHOW=sessionx run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: leads line 1 with the name from the matching registry file" {
  make_registry "other-session" decoy 0 200
  make_registry "$TEST_SID" extension-69 1 100
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: reads the registry fresh on every run" {
  make_registry "$TEST_SID" extension-69
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
  make_registry "$TEST_SID" renamed
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ renamed  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: no matching registry file shows nothing" {
  make_registry "other-session" decoy
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$status" -eq 0 ]
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: missing registry directory shows nothing" {
  CLAUDE_STATUSLINE_SHOW=session CLAUDE_CONFIG_DIR="$BATS_TEST_TMPDIR/none" run run_sl
  [ "$status" -eq 0 ]
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: the newest updatedAt wins for a shared session id" {
  make_registry "$TEST_SID" stale 1 100
  make_registry "$TEST_SID" resumed 2 200
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ resumed  ✦ Opus 4.6  █░░░░ 25%" ]
  make_registry "$TEST_SID" stale 1 300
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ stale  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: no match never reads files from the working directory" {
  mkdir "$BATS_TEST_TMPDIR/cwd"
  printf '{"name":"leaked"}' > "$BATS_TEST_TMPDIR/cwd/package.json"
  make_registry "other-session" decoy
  cd "$BATS_TEST_TMPDIR/cwd"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a config dir with a space still resolves" {
  CLAUDE_CONFIG_DIR="$BATS_TEST_TMPDIR/sp ace"
  make_registry "$TEST_SID" extension-69 1 100
  make_registry "$TEST_SID" spaced 2 200
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ spaced  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a long name is middle-truncated" {
  make_registry "$TEST_SID" abcdefghijklmnopqrstuvwxyz
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ abcdefghi…rstuvwxyz  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a record with spaces around its colons still matches" {
  mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
  printf '{"sessionId" : "%s", "name" : "spaced-out", "updatedAt" : 1}' "$TEST_SID" \
    > "$CLAUDE_CONFIG_DIR/sessions/1.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ spaced-out  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a malformed record from another session doesn't hide the name" {
  make_registry "$TEST_SID" extension-69 1 100
  printf '{"sessionId":"other","name":' > "$CLAUDE_CONFIG_DIR/sessions/2.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: control characters are dropped" {
  mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
  printf '{"sessionId":"%s","name":"a\\u001b[2Jb\\nc\\u0085d","updatedAt":1}' "$TEST_SID" \
    > "$CLAUDE_CONFIG_DIR/sessions/1.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  # An escape that survived would stay in plain(), which strips only colors
  [ "$(plain)" = "⌂ a[2Jbcd  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a name that isn't a string shows nothing" {
  mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
  printf '{"sessionId":"%s","name":7,"updatedAt":1}' "$TEST_SID" > "$CLAUDE_CONFIG_DIR/sessions/1.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a half-written record for the same session is skipped" {
  make_registry "$TEST_SID" extension-69 1 100
  printf '{"sessionId":"%s","name":' "$TEST_SID" > "$CLAUDE_CONFIG_DIR/sessions/2.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a pretty-printed record still resolves" {
  mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
  printf '{\n  "sessionId": "%s",\n  "name": "pretty",\n  "updatedAt": 1\n}\n' "$TEST_SID" \
    > "$CLAUDE_CONFIG_DIR/sessions/1.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ pretty  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: on an updatedAt tie the last file by name wins" {
  make_registry "$TEST_SID" stale 1 100
  make_registry "$TEST_SID" resumed 2 100
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ resumed  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: an updatedAt that isn't a number ranks lowest" {
  make_registry "$TEST_SID" numeric 1 5
  printf '{"sessionId":"%s","name":"text","updatedAt":"6"}' "$TEST_SID" > "$CLAUDE_CONFIG_DIR/sessions/2.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ numeric  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: zero-width and bidi characters are dropped" {
  mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
  printf '{"sessionId":"%s","name":"a\\u202eb\\u200bc\\u2066d\\u061ce\\u2060f\\ufeffg\\u2028h\\u00adi","updatedAt":1}' "$TEST_SID" \
    > "$CLAUDE_CONFIG_DIR/sessions/1.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ abcdefghi  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a name that's only whitespace shows nothing" {
  make_registry "$TEST_SID" "   "
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: CLAUDE_STATUSLINE_HIDE wins over SHOW" {
  make_registry "$TEST_SID" extension-69
  CLAUDE_STATUSLINE_SHOW=session CLAUDE_STATUSLINE_HIDE=session run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: the zero-width joiner in an emoji sequence is kept" {
  make_registry "$TEST_SID" "$(printf 'dev-\342\200\215x')"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "$(printf '⌂ dev-\342\200\215x  ✦ Opus 4.6  █░░░░ 25%%')" ]
}

@test "name: a hidden .json file is ignored, as the script's glob skips it" {
  make_registry "$TEST_SID" extension-69 1 100
  printf '{"sessionId":"%s","name":"hidden","updatedAt":200}' "$TEST_SID" > "$CLAUDE_CONFIG_DIR/sessions/.2.json"
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "name: a wide name is cut by columns in the binary, characters in the script" {
  make_registry "$TEST_SID" 日本語のブランチ名です
  CLAUDE_STATUSLINE_SHOW=session run run_sl
  if [ -n "${STATUSLINE_BIN:-}" ]; then
    [ "$(plain)" = "⌂ 日本語の…チ名です  ✦ Opus 4.6  █░░░░ 25%" ]
  else
    [ "$(plain)" = "⌂ 日本語のブランチ名です  ✦ Opus 4.6  █░░░░ 25%" ]
  fi
}
