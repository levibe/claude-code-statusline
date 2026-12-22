#!/usr/bin/env bats

load 'helpers'

# ─── Model validation ───

@test "model: accepts 'Opus 4.6'" {
  run run_sl "Opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "model: rejects a name spanning two lines" {
  run run_sl "$(printf 'Opus 4.6\nOpus 4.7')"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
  [ "$(printf '%s\n' "$output" | wc -l | tr -d ' ')" -eq 1 ]
  [ "$(wc -l < "/tmp/claude-code-statusline-model-$TEST_SID" 2>/dev/null || echo 0)" -le 3 ]
}

@test "model: accepts 'Sonnet 4.6'" {
  run run_sl "Sonnet 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Sonnet 4.6"* ]] || false
}

@test "model: accepts 'Haiku 4.5'" {
  run run_sl "Haiku 4.5"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Haiku 4.5"* ]] || false
}

@test "model: accepts bare major version 'Fable 5'" {
  run run_sl "Fable 5"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Fable 5"* ]] || false
}

@test "model: strips parenthetical suffix 'Opus 4.6 (1M context)'" {
  run run_sl "Opus 4.6 (1M context)"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "model: no size after the name, whatever the context window" {
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "" "" "" "" "" "" 1000000
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "model: rejects garbled 'Op.6'" {
  run run_sl "Op.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "model: rejects truncated 'Son'" {
  run run_sl "Son"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "model: rejects lowercase 'opus 4.6'" {
  run run_sl "opus 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "model: rejects trailing text 'Opus 4.6 extra'" {
  run run_sl "Opus 4.6 extra"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "model: rejects multi-word name 'Sonnet Max 4.6'" {
  run run_sl "Sonnet Max 4.6"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "model: passes through 'unknown' as-is" {
  run run_sl "unknown"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

# ─── Model cache ───

@test "cache: first invocation initializes cache file" {
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000
  [ -f "/tmp/claude-code-statusline-model-${TEST_SID}" ]
  [ "$(cached_model)" = "Opus 4.6" ]
  [ "$(cached_duration)" = "60000" ]
}

@test "cache: unknown model does not create cache file" {
  run run_sl "unknown" 25 "$TEST_SID" 60000
  [ ! -f "/tmp/claude-code-statusline-model-${TEST_SID}" ]
}

@test "cache: preserved when duration unchanged (no new activity)" {
  invoke "Opus 4.6" 25 "$TEST_SID" 60000
  # Same duration, CC now reports Sonnet -- cache should win
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 60000
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  [ "$(cached_model)" = "Opus 4.6" ]
}

@test "cache: updated when duration increases with known model" {
  invoke "Opus 4.6" 25 "$TEST_SID" 60000
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 120000
  [[ "$(plain)" == *"✦ Sonnet 4.6"* ]] || false
  [ "$(cached_model)" = "Sonnet 4.6" ]
  [ "$(cached_duration)" = "120000" ]
}

@test "cache: NOT updated when duration increases with garbled model" {
  invoke "Opus 4.6" 25 "$TEST_SID" 60000
  # Garbled name fails validation -> treated as unknown -> cache preserved
  run run_sl "Op.6" 25 "$TEST_SID" 120000
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  [ "$(cached_model)" = "Opus 4.6" ]
}

@test "cache: session restart (duration decreases) resets cache" {
  invoke "Opus 4.6" 25 "$TEST_SID" 120000
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 5000
  [[ "$(plain)" == *"✦ Sonnet 4.6"* ]] || false
  [ "$(cached_model)" = "Sonnet 4.6" ]
  [ "$(cached_duration)" = "5000" ]
}

@test "cache: session restart with unknown model shows unknown" {
  invoke "Opus 4.6" 25 "$TEST_SID" 120000
  run run_sl "unknown" 25 "$TEST_SID" 5000
  # Restart detected but model is unknown -- display shows unknown
  # (old cache is from previous session lifecycle, not reused)
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "cache: sessions are fully isolated" {
  invoke "Opus 4.6" 25 "${TEST_SID}-a" 60000
  invoke "Sonnet 4.6" 25 "${TEST_SID}-b" 60000
  [ "$(cached_model "${TEST_SID}-a")" = "Opus 4.6" ]
  [ "$(cached_model "${TEST_SID}-b")" = "Sonnet 4.6" ]
}

@test "cache: truncated 1-line cache file falls through gracefully" {
  # Simulate a corrupted/truncated cache with only the model line
  printf 'Opus 4.6\n' > "/tmp/claude-code-statusline-model-${TEST_SID}"
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 60000
  [ "$status" -eq 0 ]
  # duration_ms (60000) > cached_duration (0, missing line), so cache is updated
  [[ "$(plain)" == *"✦ Sonnet 4.6"* ]] || false
  [ "$(cached_model)" = "Sonnet 4.6" ]
}

@test "cache: a 3-line cache from before 1.16 keeps its model and duration" {
  printf 'Opus 4.6\n1000000\n60000\n' > "/tmp/claude-code-statusline-model-${TEST_SID}"
  # Same duration: no new activity, so the cached model shows
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 60000
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  # New activity rewrites it in two lines
  run run_sl "Sonnet 4.6" 25 "$TEST_SID" 120000
  [[ "$(plain)" == *"✦ Sonnet 4.6"* ]] || false
  [ "$(cat "/tmp/claude-code-statusline-model-${TEST_SID}")" = $'Sonnet 4.6\n120000' ]
}

@test "cache: empty session_id bypasses caching" {
  run run_sl "Opus 4.6" 25 "" 60000
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  # No cache file for empty session (safe_id is empty, caching is skipped)
  [ ! -f "/tmp/claude-code-statusline-model-" ]
}

@test "model: a link planted at the cache path is replaced, not followed" {
  printf 'keep\n' > "$BATS_TEST_TMPDIR/target"
  ln -s "$BATS_TEST_TMPDIR/target" "/tmp/claude-code-statusline-model-$TEST_SID"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000
  [ "$(cat "$BATS_TEST_TMPDIR/target")" = keep ]
  [ ! -L "/tmp/claude-code-statusline-model-$TEST_SID" ]
  [ "$(sed -n 1p "/tmp/claude-code-statusline-model-$TEST_SID")" = "Opus 4.6" ]
}

@test "model: a directory at the cache path is left alone, not written into" {
  mkdir "/tmp/claude-code-statusline-model-$TEST_SID"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  local entries
  entries=$(ls -A "/tmp/claude-code-statusline-model-$TEST_SID" | wc -l | tr -d ' ')
  rmdir "/tmp/claude-code-statusline-model-$TEST_SID"
  [ "$entries" -eq 0 ]
}
