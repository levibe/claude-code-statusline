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
  run run_sl "Opus 4.6" 75
  # 208's standard RGB, which a theme can't restyle
  [[ "$output" == *$'\033[38;2;255;135;0m'"███"* ]] || false
  run run_sl "Opus 4.6" 50
  # Yellow's own RGB
  [[ "$output" == *$'\033[38;2;247;220;59m'"██"* ]] || false
  run run_sl "Opus 4.6" 40
  # Yellow-green's own RGB
  [[ "$output" == *$'\033[38;2;178;212;78m'"██"* ]] || false
}

@test "color: 24-bit grays when COLORTERM is 24bit" {
  export COLORTERM=24bit
  run run_sl "Opus 4.6" 34
  [[ "$output" == *$'\033[38;2;158;158;158m'"█"* ]] || false
}

# Args: used tokens
run_used() {
  run run_sl "Opus 4.6" "$1" "$TEST_SID" 60000 "$2"
}

@test "percentage: 100% is where Claude Code compacts, 33k short of the window" {
  # 400k window
  run_used 50 200000
  [[ "$(plain)" == *" 54%"* ]] || false
  run_used 89 356000
  [[ "$(plain)" == *" 97%"* ]] || false
  run_used 92 367000
  [[ "$(plain)" == *" 100%"* ]] || false
  # 1M window
  run_used 97 967000
  [[ "$(plain)" == *" 100%"* ]] || false
}

@test "percentage: doesn't drop as the context grows" {
  # All 89-90% of a 400k window
  run_used 89 354000
  [[ "$(plain)" == *" 96%"* ]] || false
  run_used 89 357999
  [[ "$(plain)" == *" 97%"* ]] || false
  run_used 90 358000
  [[ "$(plain)" == *" 97%"* ]] || false
  run_used 90 363900
  [[ "$(plain)" == *" 99%"* ]] || false
}

@test "percentage: CLAUDE_AUTOCOMPACT_PCT_OVERRIDE doesn't change it" {
  export CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50
  run_used 89 356000
  [[ "$(plain)" == *" 97%"* ]] || false
}

@test "percentage: capped at 100% past the compaction point" {
  run_used 100 400000
  [[ "$(plain)" == *" 100%"* ]] || false
}

@test "percentage: as sent under 10%" {
  run_used 9 36000
  [[ "$(plain)" == *" 9%"* ]] || false
  run_used 10 40000
  [[ "$(plain)" == *" 10%"* ]] || false
}

@test "percentage: as sent when the token count is missing or doesn't fit" {
  for tokens in 0 -5 5000 null '"356000"' 9999999999999999; do
    run_used 89 "$tokens"
    [[ "$(plain)" == *" 89%"* ]] || false
  done
}

@test "percentage: as sent when the environment turns autocompact off" {
  export DISABLE_AUTO_COMPACT=1
  run_used 89 356000
  [[ "$(plain)" == *" 89%"* ]] || false
  export DISABLE_AUTO_COMPACT=0
  run_used 89 356000
  [[ "$(plain)" == *" 97%"* ]] || false
  unset DISABLE_AUTO_COMPACT
  export DISABLE_COMPACT=true
  run_used 89 356000
  [[ "$(plain)" == *" 89%"* ]] || false
}

@test "percentage: as sent when settings turn autocompact off" {
  local project="$BATS_TEST_TMPDIR/project"
  mkdir -p "$CLAUDE_CONFIG_DIR" "$project/.claude"
  echo '{"autoCompactEnabled":false}' > "$CLAUDE_CONFIG_DIR/settings.json"
  run run_sl "Opus 4.6" 89 "$TEST_SID" 60000 356000 0 "$project"
  [[ "$(plain)" == *" 89%"* ]] || false
  # Only a real boolean counts
  echo '{"autoCompactEnabled":"false"}' > "$CLAUDE_CONFIG_DIR/settings.json"
  run run_sl "Opus 4.6" 89 "$TEST_SID" 60000 356000 0 "$project"
  [[ "$(plain)" == *" 97%"* ]] || false
  echo '{"autoCompactEnabled":false}' > "$CLAUDE_CONFIG_DIR/settings.json"
  # The project's settings win over the user's, and its local ones over both
  echo '{"autoCompactEnabled":true}' > "$project/.claude/settings.json"
  run run_sl "Opus 4.6" 89 "$TEST_SID" 60000 356000 0 "$project"
  [[ "$(plain)" == *" 97%"* ]] || false
  echo '{"autoCompactEnabled":false}' > "$project/.claude/settings.local.json"
  run run_sl "Opus 4.6" 89 "$TEST_SID" 60000 356000 0 "$project"
  [[ "$(plain)" == *" 89%"* ]] || false
}

@test "percentage: clamped to 0-100%" {
  run run_sl "Opus 4.6" -5
  [[ "$(plain)" == *" 0%"* ]] || false
  run run_sl "Opus 4.6" 120
  [[ "$(plain)" == *" 100%"* ]] || false
  run run_sl "Opus 4.6" 99999999999
  [[ "$(plain)" == *" 100%"* ]] || false
}
