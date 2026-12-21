#!/usr/bin/env bats

load 'helpers'

# Nerd Font icons (Material Design), as their UTF-8 bytes
FOLDER=$(printf '\363\260\211\226')    # md-folder_outline
MAIN=$(printf '\363\260\230\254')      # md-source_branch
WORKTREE=$(printf '\363\260\263\217')  # md-source_repository
MODEL=$(printf '\363\260\253\242\302\240') # md-star_four_points, then a no-break space
BOLT=$(printf '\363\261\220\213')      # md-lightning_bolt

# This machine's OS logo
os_logo() {
  case $(uname -s) in
    Darwin) printf '\363\260\200\265' ;;  # md-apple
    Linux) printf '\363\260\214\275' ;;   # md-linux
    MINGW* | MSYS* | CYGWIN*) printf '\363\260\226\263' ;; # md-microsoft_windows
    *) printf '\363\260\215\271' ;;       # md-monitor
  esac
}

@test "icons: plain Unicode by default" {
  add_message 10 0 0 1000 500
  run run_tpm
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%  ϟ 500 tpm" ]
}

@test "icons: CLAUDE_STATUSLINE_ICONS=nerd swaps the model and throughput glyphs" {
  add_message 10 0 0 1000 500
  CLAUDE_STATUSLINE_ICONS=nerd run run_tpm
  [ "$(plain)" = "${MODEL}Opus 4.6  █░░░░ 25%  $BOLT 500 tpm" ]
}

@test "icons: a colored bolt keeps its color" {
  add_message 10 0 0 1000 3000
  CLAUDE_STATUSLINE_ICONS=nerd run run_tpm
  [[ "$output" == *$'\033[38;5;220m'"$BOLT"* ]] || false
}

@test "icons: the branch and a worktree" {
  make_git_repo
  CLAUDE_STATUSLINE_ICONS=nerd run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "$MAIN main  ${MODEL}Opus 4.6"* ]] || false
  make_worktree wt-alpha -b feature
  CLAUDE_STATUSLINE_ICONS=nerd run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == "$WORKTREE wt-alpha feature  ${MODEL}Opus 4.6"* ]] || false
}

@test "icons: the folder leads its name instead of a trailing slash" {
  CLAUDE_STATUSLINE_ICONS=nerd CLAUDE_STATUSLINE_SHOW=dir run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 /work/my-project
  [ "$(plain)" = "$FOLDER my-project  ${MODEL}Opus 4.6  █░░░░ 25%" ]
}

@test "icons: the host shows this machine's OS logo" {
  CLAUDE_STATUSLINE_HOST=studio CLAUDE_STATUSLINE_ICONS=nerd CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "$(os_logo) studio  ${MODEL}Opus 4.6  █░░░░ 25%" ]
}

@test "icons: the session name keeps @" {
  make_registry "$TEST_SID" extension-69
  CLAUDE_STATUSLINE_ICONS=nerd CLAUDE_STATUSLINE_SHOW=session run run_sl
  [ "$(plain)" = "@extension-69  ${MODEL}Opus 4.6  █░░░░ 25%" ]
}

@test "icons: on by default in Rex, which ships the font, and off with plain" {
  make_git_repo
  make_worktree wt-alpha -b feature
  export TERM_PROGRAM=rex
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  # No padding: the icon fits its cell
  [[ "$(plain)" == "$WORKTREE wt-alpha feature  ${MODEL}Opus 4.6"* ]] || false
  CLAUDE_STATUSLINE_ICONS=plain run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == "⧉  wt-alpha feature  ✦ Opus 4.6"* ]] || false
}

@test "icons: an unknown value leaves the default" {
  CLAUDE_STATUSLINE_ICONS=fancy run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  TERM_PROGRAM=rex CLAUDE_STATUSLINE_ICONS=fancy run run_sl
  [ "$(plain)" = "${MODEL}Opus 4.6  █░░░░ 25%" ]
}
