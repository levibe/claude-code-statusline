#!/usr/bin/env bats

load 'helpers'

# ─── Bad input ───

@test "bad input: empty JSON object still produces output" {
  run sh -c 'echo "{}" | sh "$1"' _ "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
  [[ "$(plain)" == *"░░░░░ 0%"* ]] || false
}

@test "bad input: non-JSON input produces safe defaults" {
  run sh -c 'echo "not json" | sh "$1"' _ "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
  [[ "$(plain)" == *"░░░░░ 0%"* ]] || false
}

@test "bad input: missing model field shows unknown" {
  local json
  json=$(jq -n --arg sid "$TEST_SID" '{
    cwd: "",
    session_id: $sid,
    transcript_path: "",
    context_window: { used_percentage: 25, total_input_tokens: 0, total_output_tokens: 0 },
    cost: { total_duration_ms: 0 }
  }')
  run sh -c 'printf "%s" "$1" | sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown"* ]] || false
}

@test "bad input: an array cwd is not run as a command" {
  json='{"cwd":["/tmp","echo","INJECTED"],"session_id":"'"$TEST_SID"'","model":{"display_name":"Opus 4.6"}}'
  run sh -c 'printf "%s" "$1" | sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$output" != *"INJECTED"* ]] || false
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "bad input: a mistyped field keeps the others" {
  json='{"session_id":"'"$TEST_SID"'","context_window":{"used_percentage":"50"},"model":{"display_name":"Opus 4.6"}}'
  run sh -c 'printf "%s" "$1" | sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
  [[ "$(plain)" == *" 0%"* ]] || false
}

@test "bad input: a mistyped parent object keeps the fields after it" {
  json='{"session_id":"'"$TEST_SID"'","model":"Opus 4.6","context_window":{"used_percentage":50,"context_window_size":1000000},"cost":{"total_duration_ms":60000}}'
  run sh -c 'printf "%s" "$1" | CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=100 sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ unknown 1M"* ]] || false
  [[ "$(plain)" == *" 50%"* ]] || false
  json='{"session_id":"'"$TEST_SID"'-a","model":{"display_name":"Opus 4.6"},"context_window":5}'
  run sh -c 'printf "%s" "$1" | sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "bad input: backslashes in a string field keep the payload intact" {
  json='{"cwd":"C:\\temp\\new","session_id":"'"$TEST_SID"'","model":{"display_name":"Opus 4.6"}}'
  run sh -c 'printf "%s" "$1" | sh "$2"' _ "$json" "$SCRIPT"
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}
