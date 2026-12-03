#!/usr/bin/env bats

load 'helpers'

# Run with the working directory set to $1 (it needn't exist) and, when
# given, workspace.project_dir set to $2
run_dir() {
  make_json "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$1" \
    | jq --arg p "${2-}" 'if $p != "" then .workspace.project_dir = $p else . end' \
    | env CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=100 sh "$SCRIPT"
}

@test "dir: off by default" {
  run run_dir /work/my-project
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: shows the project folder, not the subfolder Claude Code is in" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /work/my-project/src /work/my-project
  [ "$(plain)" = "my-project/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: falls back to the working directory without a project dir" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /work/my-project
  [ "$(plain)" = "my-project/  ✦ Opus 4.6  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /work/my-project//
  [ "$(plain)" = "my-project/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: shows ~ at home, and the folder name below it" {
  HOME=/home/someone CLAUDE_STATUSLINE_SHOW=dir run run_dir /home/someone
  [ "$(plain)" = "~/  ✦ Opus 4.6  █░░░░ 25%" ]
  HOME=/home/someone CLAUDE_STATUSLINE_SHOW=dir run run_dir /home/someone/code
  [ "$(plain)" = "code/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: the root directory and an empty cwd show nothing" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /
  [ "$status" -eq 0 ]
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_SHOW=dir run run_dir ""
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: follows the session name and leads the branch" {
  make_registry "$TEST_SID" extension-69
  make_git_repo
  CLAUDE_STATUSLINE_SHOW=session,dir run run_dir "$TEST_GIT_REPO"
  [ "$(plain)" = "⌂ extension-69  $(basename "$TEST_GIT_REPO")/  ⌥ main  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: in a worktree, the main checkout's folder, as the branch names the worktree" {
  make_git_repo
  make_worktree review-pass -b fix/tpm
  CLAUDE_STATUSLINE_SHOW=dir run run_dir "$TEST_WORKTREE"
  [ "$(plain)" = "$(basename "$TEST_GIT_REPO")/  ⧉ review-pass fix/tpm  ✦ Opus 4.6  █░░░░ 25%" ]
  # From a subfolder too
  make_worktree_at "$TEST_GIT_REPO/.worktrees/fix-tpm2" -b fix/tpm2
  mkdir -p "$TEST_WORKTREE/src"
  CLAUDE_STATUSLINE_SHOW=dir run run_dir "$TEST_WORKTREE/src"
  [ "$(plain)" = "$(basename "$TEST_GIT_REPO")/  ⧉ fix/tpm2  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: in a worktree with the branch hidden, the worktree's folder" {
  make_git_repo
  make_worktree review-pass -b fix/tpm
  CLAUDE_STATUSLINE_SHOW=dir CLAUDE_STATUSLINE_HIDE=branch run run_dir "$TEST_WORKTREE"
  [ "$(plain)" = "review-pass/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: the project, not a worktree Claude moved into" {
  make_git_repo
  make_worktree review-pass -b fix/tpm
  CLAUDE_STATUSLINE_SHOW=dir run run_dir "$TEST_WORKTREE" "$TEST_GIT_REPO"
  [ "$(plain)" = "$(basename "$TEST_GIT_REPO")/  ⧉ review-pass fix/tpm  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: a long name is middle-truncated" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /work/abcdefghijklmnopqrstuvwxyz
  [ "$(plain)" = "abcdefghi…rstuvwxyz/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: a wide name is cut by columns in the binary, characters in the script" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir /work/日本語のブランチ名です
  if [ -n "${STATUSLINE_BIN:-}" ]; then
    [ "$(plain)" = "日本語の…チ名です/  ✦ Opus 4.6  █░░░░ 25%" ]
  else
    [ "$(plain)" = "日本語のブランチ名です/  ✦ Opus 4.6  █░░░░ 25%" ]
  fi
}

@test "dir: control characters in the name are dropped" {
  CLAUDE_STATUSLINE_SHOW=dir run run_dir "$(printf '/work/a\033[31mb')"
  [[ "$output" != *$'\033[31m'b* ]] || false
  [ "$(plain)" = "a[31mb/  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "dir: hidden when also listed in CLAUDE_STATUSLINE_HIDE" {
  CLAUDE_STATUSLINE_SHOW=dir CLAUDE_STATUSLINE_HIDE=dir run run_dir /work/my-project
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}
