#!/usr/bin/env bats

load 'helpers'

setup() {
  common_setup
  [ -n "${STATUSLINE_BIN:-}" ] || skip "Antigravity support is in the binary only"
}

# Run on a payload shaped like Antigravity CLI 1.6.2's, changed by a jq filter
run_agy() {
  jq -n --arg sid "$TEST_SID" '{
    product: "antigravity", session_id: $sid, conversation_title: "Fix the parser",
    model: {id: "Gemini Carbon (Low)", display_name: "Gemini Carbon (Low)", effort: "low"},
    context_window: {used_percentage: 50.9, total_input_tokens: 260608, context_window_size: 1048576},
    email: "someone@example.com"
  }' | jq "${1:-.}" | sh "$SCRIPT"
}

# Append a response to this test's transcript.
# Args: age_seconds step input cached output
add_step() {
  local ts
  ts=$(date -u -v-"$1"S +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || date -u -d "-$1 seconds" +%Y-%m-%dT%H:%M:%SZ)
  printf '{"step_index":%s,"source":"MODEL","type":"PLANNER_RESPONSE","created_at":"%s","input_tokens":%s,"cache_read_tokens":%s,"output_tokens":%s}\n' \
    "$2" "$ts" "$3" "$4" "$5" >> "$(transcript_path)"
}

@test "antigravity: model without its effort, and context as sent" {
  run run_agy
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: context over 100% shows as 100%" {
  run run_agy '.context_window.used_percentage = 119.3'
  [ "$(plain)" = '✦ Gemini Carbon  █████ 100%' ]
}

@test "antigravity: nothing shows for a missing model or context" {
  run run_agy '.model = null | del(.context_window)'
  [ "$status" -eq 0 ]
  [ -z "$output" ]
}

@test "antigravity: a model change shows at once" {
  run run_agy
  run run_agy '.model = {display_name: "Claude Opus 5.5 (High)", effort: "high"}'
  [ "$(plain)" = '✦ Claude Opus 5.5  ██▒░░ 50%' ]
}

@test "antigravity: session name, folder, effort and cost are opt-in" {
  local all='.cost.total_usd = 0.4213 | .workspace.project_dir = "/work/app"'
  run run_agy "$all"
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
  export CLAUDE_STATUSLINE_SHOW=session,dir,effort,cost
  run run_agy "$all"
  [ "$(plain)" = '@Fix the parser  app/  ✦ Gemini Carbon Low  ██▒░░ 50%  $0.42' ]
}

@test "antigravity: never shows the account's email" {
  export CLAUDE_STATUSLINE_SHOW=session,host,dir,effort,cost
  run run_agy
  [[ "$output" != *example.com* ]] || false
}

@test "antigravity: branch and diff come from the workspace" {
  make_git_repo feature
  echo one > "$TEST_GIT_REPO/new"
  run run_agy ".workspace.current_dir = \"$TEST_GIT_REPO\""
  [ "$(plain)" = '⌥ feature  +1  ✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: limits are the model's own" {
  local quota='.quota = {
    "gemini-5h": {remaining_fraction: 0.2, reset_in_seconds: 0},
    "gemini-weekly": {remaining_fraction: 0.1},
    "3p-5h": {remaining_fraction: 0.05}}'
  run run_agy "$quota"
  [ "$(plain)" = $'✦ Gemini Carbon  ██▒░░ 50%\n5h 80% 0s  7d 90%' ]
  run run_agy "$quota | .model.display_name = \"Claude Opus 5.5 (Low)\""
  [ "$(plain)" = $'✦ Claude Opus 5.5  ██▒░░ 50%\n5h 95%' ]
}

@test "antigravity: quiet limits hide from the first message on" {
  local quota='.quota."gemini-5h" = {remaining_fraction: 0.97}'
  run run_agy "$quota | .session_id = \"\""
  [ "$(plain)" = $'✦ Gemini Carbon  ██▒░░ 50%\n5h 3%' ]
  run run_agy "$quota"
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: throughput counts new tokens in the last 5 minutes" {
  local with=".transcript_path = \"$(transcript_path)\""
  add_step 30 1 10000 0 500
  # 500 out, then 2k new tokens and another 500 out
  add_step 10 3 2500 10000 500
  run run_agy "$with"
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%  ϟ 3.0k tpm' ]
  CLAUDE_STATUSLINE_HIDE=tpm run run_agy "$with"
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: old responses don't count" {
  add_step 900 1 10000 0 5000
  run run_agy ".transcript_path = \"$(transcript_path)\""
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: malformed fields hide only themselves" {
  run run_agy '.quota = "x" | .cost = [] | .transcript_path = 3 | .workspace = 1 | .conversation_title = {}'
  [ "$status" -eq 0 ]
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: a used-up limit shows, one with no value doesn't" {
  run run_agy '.quota = {"gemini-5h": {remaining_fraction: 0, reset_in_seconds: 0}, "gemini-weekly": {reset_in_seconds: 60}}'
  [ "$(plain)" = $'✦ Gemini Carbon  ██▒░░ 50%\n5h 100% 0s' ]
}

@test "antigravity: no limits without a model, or for Orchestrator" {
  local quota='.quota."gemini-5h" = {remaining_fraction: 0.1}'
  run run_agy "$quota | .model = null"
  [ "$(plain)" = '██▒░░ 50%' ]
  run run_agy "$quota | .model.display_name = \"Orchestrator (Neon)\""
  [ "$(plain)" = '✦ Orchestrator (Neon)  ██▒░░ 50%' ]
}

@test "antigravity: a Git that hangs leaves the rest within 5 seconds" {
  mkdir "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nsleep 20\n' > "$BATS_TEST_TMPDIR/bin/git"
  chmod +x "$BATS_TEST_TMPDIR/bin/git"
  local start=$SECONDS
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run run_agy '.workspace.current_dir = "/tmp"'
  [ $((SECONDS - start)) -le 5 ]
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: the Git limit covers lookups that run one after another" {
  mkdir "$BATS_TEST_TMPDIR/bin"
  # HEAD is a detached checkout, which takes a second lookup
  printf '#!/bin/sh\nsleep 3\necho HEAD\n' > "$BATS_TEST_TMPDIR/bin/git"
  chmod +x "$BATS_TEST_TMPDIR/bin/git"
  local start=$SECONDS
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run run_agy '.workspace.current_dir = "/tmp"'
  [ $((SECONDS - start)) -le 5 ]
  [ "$(plain)" = '✦ Gemini Carbon  ██▒░░ 50%' ]
}

@test "antigravity: a slow worktree lookup doesn't cost the branch" {
  make_git_repo feature
  mkdir "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\ncase "$*" in *--git-common-dir*) sleep 20 ;; esac\nexec "%s" "$@"\n' "$(command -v git)" > "$BATS_TEST_TMPDIR/bin/git"
  chmod +x "$BATS_TEST_TMPDIR/bin/git"
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run run_agy ".workspace.current_dir = \"$TEST_GIT_REPO\""
  [ "$(plain)" = '⌥ feature  ✦ Gemini Carbon  ██▒░░ 50%' ]
}
