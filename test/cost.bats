#!/usr/bin/env bats

load 'helpers'

# Run with cost.total_cost_usd set to $1 (any JSON value)
run_cost() {
  make_json | jq --argjson usd "$1" '.cost.total_cost_usd = $usd' \
    | env CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=100 sh "$SCRIPT"
}

@test "cost: off by default" {
  run run_cost 1.5
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "cost: ends line 1 in dollars and cents" {
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 1.5
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$1.50" ]
}

@test "cost: rounds to the nearest dollar from \$1000" {
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 999.99
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$999.99" ]
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 1000
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$1000" ]
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 1234.49
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$1234" ]
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 1234.5
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$1235" ]
}

@test "cost: rounds to the nearest cent" {
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 0.29
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$0.29" ]
  CLAUDE_STATUSLINE_SHOW=cost run run_cost 1.235
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  \$1.24" ]
}

@test "cost: under half a cent, missing, or not a number shows nothing" {
  for usd in 0 0.004 -2 '"1.50"' null 1e300; do
    CLAUDE_STATUSLINE_SHOW=cost run run_cost "$usd"
    [ "$status" -eq 0 ]
    [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  done
}

@test "cost: follows the throughput" {
  add_message 10 0 0 1000 3000
  make_json "Opus 4.6" 25 "$TEST_SID" 60000 0 0 "" "$(transcript_path)" \
    | jq '.cost.total_cost_usd = 2' > "$BATS_TEST_TMPDIR/payload.json"
  run env CLAUDE_STATUSLINE_SHOW=cost CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=100 sh "$SCRIPT" < "$BATS_TEST_TMPDIR/payload.json"
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  ϟ 3.0k tpm  \$2.00" ]
}

@test "cost: hidden when also listed in CLAUDE_STATUSLINE_HIDE" {
  CLAUDE_STATUSLINE_SHOW=cost CLAUDE_STATUSLINE_HIDE=cost run run_cost 1.5
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}
