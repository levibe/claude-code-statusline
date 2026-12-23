#!/usr/bin/env bats

load 'helpers'

# Run the script with a prompt_cache object added to the standard payload.
# Args: warm expires_at [rl_5h_pct rl_5h_reset]
run_cache() {
  local warm="$1" expires="$2" rl_pct="${3:-}" rl_reset="${4:-}"
  make_json "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "" "" "$rl_pct" "$rl_reset" "" "" \
    | jq --argjson warm "$warm" --argjson exp "$expires" \
        '.prompt_cache = { warm: $warm, ttl: "1h", expires_at: $exp }' \
    | sh "$SCRIPT"
}

# ─── Visibility ───

@test "cache: hidden when prompt_cache absent" {
  run run_sl "Opus 4.6" 25
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"cache"* ]] || false
}

@test "cache: hidden when expires_at is null" {
  run run_cache true null
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"cache"* ]] || false
}

@test "cache: hidden when expires_at is non-numeric, other fields unaffected" {
  run run_cache true '"soon"'
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"cache"* ]] || false
  [[ "$(plain)" == *"Opus 4.6"* ]] || false
}

@test "cache: hidden while warm with more than 15m left" {
  now=$(date +%s)
  # 5s past the edge leaves room for a clock tick; the exact edge is a unit test in render.rs
  run run_cache true $((now + 905))
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"cache"* ]] || false
  [[ "$(plain)" != *$'\n'* ]] || false
}

@test "cache: line 2 holds only the cache segment when rate limits are hidden" {
  now=$(date +%s)
  # Mid-minute so a one-second tick between this clock and the script's still floors to 8m
  run run_cache true $((now + 510))
  [ "$status" -eq 0 ]
  [ "$(plain | sed -n '2p')" = "cache 8m" ]
}

@test "cache: rendered after rate limits with the standard separator" {
  now=$(date +%s)
  run run_cache true $((now + 510)) 80 $((now + 3600))
  [ "$status" -eq 0 ]
  [[ "$(plain | sed -n '2p')" == "5h 80% "*"  cache 8m" ]] || false
}

# ─── Countdown tiers ───

@test "cache: yellow at the 15m threshold" {
  now=$(date +%s)
  # 900s reads 15m, or 14m if a second ticks before the script runs; either is yellow
  run run_cache true $((now + 900))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;220m'"cache "* ]] || false
}

@test "cache: yellow at 10m" {
  now=$(date +%s)
  run run_cache true $((now + 630))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;220m'"cache 10m"* ]] || false
}

@test "cache: orange under 10m" {
  now=$(date +%s)
  run run_cache true $((now + 570))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;208m'"cache 9m"* ]] || false
}

@test "cache: shown in yellow between 10m and 15m" {
  now=$(date +%s)
  run run_cache true $((now + 750))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;220m'"cache 12m"* ]] || false
}

@test "cache: orange at 5m" {
  now=$(date +%s)
  run run_cache true $((now + 330))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;208m'"cache 5m"* ]] || false
}

@test "cache: red under 5m" {
  now=$(date +%s)
  run run_cache true $((now + 270))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;203m'"cache 4m"* ]] || false
}

@test "cache: under a minute floors to <1m instead of seconds" {
  now=$(date +%s)
  run run_cache true $((now + 30))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;203m'"cache <1m"* ]] || false
  [[ "$(plain)" != *"30s"* ]] || false
}

# ─── Cold ───

@test "cache: cold in blue once expires_at has passed" {
  now=$(date +%s)
  run run_cache true $((now - 5))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;5;63m'"cache cold"* ]] || false
}

@test "cache: cold uses its own blue when COLORTERM is truecolor" {
  export COLORTERM=truecolor
  now=$(date +%s)
  run run_cache true $((now - 5))
  [ "$status" -eq 0 ]
  [[ "$output" == *$'\033[38;2;91;139;255m'"cache cold"* ]] || false
}

@test "cache: cold at the exact expiry second" {
  now=$(date +%s)
  run run_cache true "$now"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"cache cold"* ]] || false
}

@test "cache: cold when warm is false even with a future expires_at" {
  now=$(date +%s)
  run run_cache false $((now + 3000))
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"cache cold"* ]] || false
}
