#!/usr/bin/env bats

load 'helpers'

# The binary shows the branch's pull request from a cache that a detached copy
# of itself fills with gh in the background. These drive that with the fake
# gh in test/fake-gh, answering from files in $FAKE_GH. statusline.sh doesn't
# show the pull request, so they run against the binary only.

setup() {
  [ -n "${STATUSLINE_BIN:-}" ] || skip "the shell script doesn't show the pull request"
  common_setup
  export FAKE_GH="$BATS_TEST_TMPDIR/gh"
  mkdir -p "$FAKE_GH"
  make_git_repo 57-pr-status
}

pr_dir() { printf '%s/claude-code-statusline/pr' "$XDG_CACHE_HOME"; }

# The cache file: hex-named, unlike its temp files (name.suffix)
cache_file() { find "$(pr_dir)" -type f ! -name '*.*' 2>/dev/null; }

# Write the PR gh returns for a token ($1, "active" for gh's active account);
# $2 is jq merged into an open, mergeable PR #57 on this branch
fake_pr() {
  local extra=${2:-'{}'}
  jq -n "{number: 57, url: \"https://github.com/o/r/pull/57\", state: \"OPEN\",
    headRefName: \"57-pr-status\", isDraft: false, mergeable: \"MERGEABLE\",
    reviewDecision: \"\", mergeStateStatus: \"CLEAN\", statusCheckRollup: []} + $extra" \
    > "$FAKE_GH/$1.json"
}

# Sign a second account in to the fake gh: login $1 with token $2
fake_account() {
  printf '{"hosts":{"github.com":[{"login":"me","active":true,"state":"success"},{"login":"%s","active":false,"state":"success"}]}}' \
    "$1" > "$FAKE_GH/status.json"
  printf '%s\n' "$2" > "$FAKE_GH/token-$1"
}

# The statusline in the test repo, with $PAYLOAD_PR as the PR Claude Code
# names in its payload (none when unset)
sl() {
  make_json "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO" \
    | jq --argjson n "${PAYLOAD_PR:-null}" 'if $n then .pr = {number: $n} else . end' \
    | sh "$SCRIPT"
}

# Run once to start the background lookup, wait for it to write the cache,
# then run again to show what it found
run_pr() {
  sl > /dev/null
  local i
  for i in $(seq 1 250); do
    [ -s "$(cache_file)" ] && break
    sleep 0.02
  done
  run sl
}

# Look the PR up again, in the foreground so nothing races the assertions,
# then show it. The cache is touched as a background run would claim it, so
# showing it doesn't start another lookup
refresh_pr() {
  : > "$FAKE_GH/calls"
  local cache
  cache=$(cache_file)
  "$STATUSLINE_BIN" --background-pr "$TEST_GIT_REPO" 57-pr-status "${PAYLOAD_PR:-}" "$cache"
  touch "$cache"
  run sl
}

@test "pr: hidden when the branch has no pull request" {
  run_pr
  [ "$status" -eq 0 ]
  [[ "$(plain)" != *"#"* ]] || false
  [ "$(printf '%s\n' "$output" | wc -l | tr -d ' ')" -eq 1 ]
}

@test "pr: ready to merge, green, first on line 2, linked to the PR" {
  fake_pr active
  run_pr
  [[ "$(plain)" == *$'\n#57 ready to merge'* ]] || false
  [[ "$output" == *$'\033]8;;https://github.com/o/r/pull/57\a\033[38;5;114m#57 ready to merge'* ]] || false
}

@test "pr: a failed check, red, linked to its run" {
  fake_pr active '{statusCheckRollup: [{__typename: "CheckRun", name: "test (ubuntu)", status: "COMPLETED", conclusion: "FAILURE", detailsUrl: "https://x/run/1"}]}'
  run_pr
  [[ "$output" == *$'\033]8;;https://x/run/1\a\033[38;5;203m#57 test (ubuntu) failed'* ]] || false
}

@test "pr: merged, in its own purple when COLORTERM is truecolor" {
  fake_pr active '{state: "MERGED"}'
  export COLORTERM=truecolor
  run_pr
  [[ "$output" == *$'\033[38;2;167;147;244m#57 merged'* ]] || false
}

@test "pr: hiding it skips gh" {
  fake_pr active
  export CLAUDE_STATUSLINE_HIDE=pr
  run sl
  [[ "$(plain)" != *"#57"* ]] || false
  # A lookup claims the cache file before it starts
  [ -z "$(cache_file)" ]
}

@test "pr: asks another signed-in account when the active one can't see the repo" {
  touch "$FAKE_GH/active.noaccess"
  fake_account work tok-work
  fake_pr tok-work
  run_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "active checks
tok-work checks" ]
}

@test "pr: asks the account that answered first next time" {
  touch "$FAKE_GH/active.noaccess"
  fake_account work tok-work
  fake_pr tok-work
  run_pr
  refresh_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "tok-work checks" ]
}

@test "pr: without access to checks, shows the pull request as open" {
  fake_pr active '{mergeStateStatus: "BLOCKED"}'
  touch "$FAKE_GH/active.nochecks"
  run_pr
  [[ "$output" == *$'\033[38;5;247m#57 open'* ]] || false
}

@test "pr: without access to checks, ready when GitHub says it can merge" {
  fake_pr active '{mergeStateStatus: "CLEAN"}'
  touch "$FAKE_GH/active.nochecks"
  run_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
}

@test "pr: without access to checks, still shows a draft" {
  fake_pr active '{isDraft: true}'
  touch "$FAKE_GH/active.nochecks"
  run_pr
  [[ "$(plain)" == *"#57 draft"* ]] || false
}

@test "pr: keeps the last answer when gh fails" {
  fake_pr active
  run_pr
  echo "error connecting to api.github.com" > "$FAKE_GH/active.err"
  refresh_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "active checks" ]
}

@test "pr: after a branch switch, shows the new branch's own pull request" {
  # Claude Code keeps the session's PR #42, from another branch, in its payload
  fake_pr active
  fake_pr active.42 '{number: 42, headRefName: "other-branch"}'
  PAYLOAD_PR=42 run_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  # Having learned #42 is another branch's, it asks only about this branch's
  PAYLOAD_PR=42 refresh_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "active checks" ]
}

@test "pr: hiding the branch and diff keeps the pull request" {
  fake_pr active
  export CLAUDE_STATUSLINE_HIDE=branch,diff
  run_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
}

@test "pr: skips gh on a detached HEAD" {
  fake_pr active
  git -C "$TEST_GIT_REPO" checkout -q --detach
  run sl
  [[ "$(plain)" != *"#57"* ]] || false
  [ -z "$(cache_file)" ]
}

@test "pr: open, not ready, when GitHub won't merge it with all checks passed" {
  fake_pr active '{mergeStateStatus: "BLOCKED"}'
  run_pr
  [[ "$(plain)" == *"#57 open"* ]] || false
}

@test "pr: drops the answer when the checkout moved during the lookup" {
  fake_pr active
  touch "$FAKE_GH/active.checkout"
  "$STATUSLINE_BIN" --background-pr "$TEST_GIT_REPO" 57-pr-status "" "$BATS_TEST_TMPDIR/cache-file"
  [ "$(cat "$FAKE_GH/calls")" = "active checks" ]
  [ ! -e "$BATS_TEST_TMPDIR/cache-file" ]
}

@test "pr: shows the branch's own when the payload's PR isn't in this repo" {
  fake_pr active
  PAYLOAD_PR=42 run_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
}

@test "pr: an expired token moves on to the next account" {
  echo "HTTP 401: Bad credentials (https://api.github.com/graphql)" > "$FAKE_GH/tok-work.err"
  fake_account work tok-work
  fake_pr active
  # Remembered from an earlier answer
  run_pr
  jq -c '. + {account: "work"}' "$(cache_file)" > "$FAKE_GH/c" && mv "$FAKE_GH/c" "$(cache_file)"
  refresh_pr
  [[ "$(plain)" == *"#57 ready to merge"* ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "tok-work checks
active checks" ]
}
