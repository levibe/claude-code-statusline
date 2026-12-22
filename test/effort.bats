#!/usr/bin/env bats

load 'helpers'

# Args: a jq filter adding effort and fast mode to the payload
run_effort() {
  make_json | jq "$1" | sh "$SCRIPT"
}

high_fast='.effort.level = "high" | .fast_mode = true'

@test "effort: off by default" {
  run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "effort: shows the level and fast mode after the model" {
  export CLAUDE_STATUSLINE_SHOW=effort,fast
  run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6 high fast  █░░░░ 25%" ]
  [[ "$output" == *$'\033[38;5;247mhigh\033[0m \033[38;5;116mfast\033[0m'* ]] || false
  run run_effort '.effort.level = "xhigh" | .fast_mode = false'
  [ "$(plain)" = "✦ Opus 4.6 xhigh  █░░░░ 25%" ]
}

@test "effort: the level and fast mode turn on separately" {
  CLAUDE_STATUSLINE_SHOW=effort run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6 high  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_SHOW=fast run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6 fast  █░░░░ 25%" ]
  export CLAUDE_STATUSLINE_SHOW=effort,fast
  CLAUDE_STATUSLINE_HIDE=fast run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6 high  █░░░░ 25%" ]
}

@test "effort: a model without levels shows only fast mode, or nothing" {
  export CLAUDE_STATUSLINE_SHOW=effort,fast
  run run_effort '.fast_mode = true'
  [ "$(plain)" = "✦ Opus 4.6 fast  █░░░░ 25%" ]
  run run_effort .
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "effort: HIDE wins, and hiding the model leaves the level" {
  export CLAUDE_STATUSLINE_SHOW=effort,fast
  CLAUDE_STATUSLINE_HIDE=effort,fast run run_effort "$high_fast"
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_HIDE=model run run_effort "$high_fast"
  [ "$(plain)" = "high fast  █░░░░ 25%" ]
}

@test "effort: malformed values show nothing" {
  export CLAUDE_STATUSLINE_SHOW=effort,fast
  local bad
  for bad in '.effort = "high"' '.effort.level = 3' '.effort.level = "hi gh"' \
    '.effort.level = "high\n"' '.effort.level = "\u001b[31m"' '.fast_mode = "true"'; do
    run run_effort "$bad"
    [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  done
}
