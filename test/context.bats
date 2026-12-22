#!/usr/bin/env bats

load 'helpers'

# ─── Context bar ───

@test "bar: 0% shows all empty" {
  run run_sl "Opus 4.6" 0
  [[ "$(plain)" == *"░░░░░ 0%"* ]] || false
}

@test "bar: 6% stays empty (below +7 threshold)" {
  run run_sl "Opus 4.6" 6
  [[ "$(plain)" == *"░░░░░ 6%"* ]] || false
}

@test "bar: 7% shows light shade" {
  run run_sl "Opus 4.6" 7
  [[ "$(plain)" == *"▒░░░░ 7%"* ]] || false
}

@test "bar: 13% shows dark shade" {
  run run_sl "Opus 4.6" 13
  [[ "$(plain)" == *"▓░░░░ 13%"* ]] || false
}

@test "bar: 20% shows one full block" {
  run run_sl "Opus 4.6" 20
  [[ "$(plain)" == *"█░░░░ 20%"* ]] || false
}

@test "bar: 40% shows two full blocks" {
  run run_sl "Opus 4.6" 40
  [[ "$(plain)" == *"██░░░ 40%"* ]] || false
}

@test "bar: 47% shows two full + light shade" {
  run run_sl "Opus 4.6" 47
  [[ "$(plain)" == *"██▒░░ 47%"* ]] || false
}

@test "bar: 57% shows two full + dark shade" {
  run run_sl "Opus 4.6" 57
  [[ "$(plain)" == *"██▓░░ 57%"* ]] || false
}

@test "bar: 60% shows three full blocks" {
  run run_sl "Opus 4.6" 60
  [[ "$(plain)" == *"███░░ 60%"* ]] || false
}

@test "bar: 80% shows four full blocks" {
  run run_sl "Opus 4.6" 80
  [[ "$(plain)" == *"████░ 80%"* ]] || false
}

@test "bar: 93% shows four full + dark shade" {
  run run_sl "Opus 4.6" 93
  [[ "$(plain)" == *"████▓ 93%"* ]] || false
}

@test "bar: 100% shows all full" {
  run run_sl "Opus 4.6" 100
  [[ "$(plain)" == *"█████ 100%"* ]] || false
}

# ─── Context color tiers ───

@test "color: dim below 35%" {
  run run_sl "Opus 4.6" 34
  # \033[38;5;247m = dim gray
  [[ "$output" == *$'\033[38;5;247m'"█"* ]] || false
}

@test "color: yellow-green at 35%" {
  run run_sl "Opus 4.6" 35
  # \033[38;5;148m = yellow-green
  [[ "$output" == *$'\033[38;5;148m'"█"* ]] || false
}

@test "color: yellow at 50%" {
  run run_sl "Opus 4.6" 50
  # \033[38;5;220m = yellow
  [[ "$output" == *$'\033[38;5;220m'"██"* ]] || false
}

@test "color: orange at 75%" {
  run run_sl "Opus 4.6" 75
  # \033[38;5;208m = orange
  [[ "$output" == *$'\033[38;5;208m'"███"* ]] || false
}

@test "color: red at 90%" {
  run run_sl "Opus 4.6" 90
  # \033[38;5;203m = red
  [[ "$output" == *$'\033[38;5;203m'"████"* ]] || false
}

@test "color: 24-bit RGB when COLORTERM is truecolor" {
  export COLORTERM=truecolor
  run run_sl "Opus 4.6" 50
  # 220's standard RGB, which a theme can't restyle
  [[ "$output" == *$'\033[38;2;255;215;0m'"██"* ]] || false
}

@test "color: 24-bit grays when COLORTERM is 24bit" {
  export COLORTERM=24bit
  run run_sl "Opus 4.6" 34
  [[ "$output" == *$'\033[38;2;158;158;158m'"█"* ]] || false
}

@test "percentage: shown as Claude Code sends it, whatever the window" {
  run run_sl "Opus 4.6" 70 "" "" "" "" "" "" "" "" "" "" 200000
  [[ "$(plain)" == *" 70%"* ]] || false
  run run_sl "Opus 4.6" 97 "" "" "" "" "" "" "" "" "" "" 1000000
  [[ "$(plain)" == *" 97%"* ]] || false
}

@test "percentage: CLAUDE_AUTOCOMPACT_PCT_OVERRIDE doesn't change it" {
  export CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50
  run run_sl "Opus 4.6" 40 "" "" "" "" "" "" "" "" "" "" 200000
  [[ "$(plain)" == *" 40%"* ]] || false
}

@test "percentage: clamped to 0-100%" {
  run run_sl "Opus 4.6" -5
  [[ "$(plain)" == *" 0%"* ]] || false
  run run_sl "Opus 4.6" 120
  [[ "$(plain)" == *" 100%"* ]] || false
  run run_sl "Opus 4.6" 99999999999
  [[ "$(plain)" == *" 100%"* ]] || false
}

# ─── Autocompact window (opt-in) ───

# used percentage, tokens in the context
run_window() {
  run_sl "Opus 4.6" "$1" "$TEST_SID" 60000 "$2" 0 "" "" "" "" "" "" 1000000
}

@test "window: off by default" {
  run run_window 16 65061
  [ "$(plain)" = "✦ Opus 4.6  ▓░░░░ 16%" ]
}

@test "window: the autocompact window after the percentage, not the model's" {
  export CLAUDE_STATUSLINE_SHOW=window
  run run_window 16 65061
  [ "$(plain)" = "✦ Opus 4.6  ▓░░░░ 16% of 400k" ]
  [[ "$output" == *$'\033[38;5;247mof 400k\033[0m' ]] || false
  run run_window 50 500000
  [ "$(plain)" = "✦ Opus 4.6  ██▒░░ 50% of 1M" ]
  run run_window 50 125000
  [ "$(plain)" = "✦ Opus 4.6  ██▒░░ 50% of 250k" ]
  run run_window 50 210000
  [ "$(plain)" = "✦ Opus 4.6  ██▒░░ 50% of 420k" ]
}

@test "window: left out up to 10%, when it can't be told yet, and past 99%" {
  export CLAUDE_STATUSLINE_SHOW=window
  run run_window 0 0
  [ "$(plain)" = "✦ Opus 4.6  ░░░░░ 0%" ]
  run run_window 10 40000
  [ "$(plain)" = "✦ Opus 4.6  ▒░░░░ 10%" ]
  run run_window 11 44000
  [ "$(plain)" = "✦ Opus 4.6  ▒░░░░ 11% of 400k" ]
  run run_window 100 410000
  [ "$(plain)" = "✦ Opus 4.6  █████ 100%" ]
}

@test "window: an unusual size still shows near full" {
  export CLAUDE_STATUSLINE_SHOW=window
  run run_window 90 382500
  [ "$(plain)" = "✦ Opus 4.6  ████▒ 90% of 425k" ]
}

@test "window: bad input doesn't pick one up from the environment" {
  run env window=400000 CLAUDE_STATUSLINE_SHOW=window sh "$SCRIPT" <<< 'not json'
  [ "$(plain)" = "✦ unknown  ░░░░░ 0%" ]
}

@test "window: hidden with the context, or by name" {
  export CLAUDE_STATUSLINE_SHOW=window
  CLAUDE_STATUSLINE_HIDE=context run run_window 16 65061
  [ "$(plain)" = "✦ Opus 4.6" ]
  CLAUDE_STATUSLINE_HIDE=window run run_window 16 65061
  [ "$(plain)" = "✦ Opus 4.6  ▓░░░░ 16%" ]
}
