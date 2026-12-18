#!/usr/bin/env bats

load 'helpers'

setup() {
  common_setup
  unset CLAUDE_STATUSLINE_HOST
}

# Sets $name to what the statusline should show for this machine, found without
# its code: macOS's computer name, else the pretty hostname, else the hostname up
# to its first dot, cut to 9 characters each side past 19. Skips the test for a
# name this can't predict: one outside printable ASCII, or a pretty hostname
# with escapes or inner quotes.
machine_name() {
  name=""
  [ -x /usr/sbin/scutil ] && name=$(/usr/sbin/scutil --get ComputerName 2>/dev/null)
  if [ -z "$name" ] && [ -r /etc/machine-info ]; then
    name=$(sed -n 's/^[[:space:]]*PRETTY_HOSTNAME=//p' /etc/machine-info | tail -n 1)
    name=${name#[\"\']}
    name=${name%[\"\']}
    case $name in
      *[\\\"\']*) skip "this machine's pretty hostname has quoting the test can't predict: $name" ;;
    esac
  fi
  if [ -z "$name" ]; then
    name=$(uname -n)
    name=${name%%.*}
  fi
  if LC_ALL=C grep -q '[^ -~]' <<<"$name"; then
    skip "this machine's name has characters the test can't predict: $name"
  fi
  [ "${#name}" -le 19 ] || name="${name:0:9}…${name: -9}"
}

# Only the script runs scutil and uname: the binary reads the same names from
# a file and the kernel, which a test can't stand in for
fake() {
  mkdir -p "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\n%s\n' "$2" > "$BATS_TEST_TMPDIR/bin/$1"
  chmod +x "$BATS_TEST_TMPDIR/bin/$1"
}

@test "host: off by default" {
  CLAUDE_STATUSLINE_HOST=studio run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: shows this machine's name" {
  machine_name
  CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ $name  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: CLAUDE_STATUSLINE_HOST replaces the name, spaces and dots kept" {
  CLAUDE_STATUSLINE_HOST="Build Box.2" CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ Build Box.2  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: a blank CLAUDE_STATUSLINE_HOST falls back to the machine's name" {
  machine_name
  CLAUDE_STATUSLINE_HOST=" " CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ $name  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: control characters are dropped" {
  CLAUDE_STATUSLINE_HOST="$(printf 'a\033[2Jb\342\200\256c')" CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ a[2Jbc  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: a stray non-UTF-8 byte in CLAUDE_STATUSLINE_HOST shows as �" {
  CLAUDE_STATUSLINE_HOST="$(printf 'a\377b')" CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ a�b  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: a long name is middle-truncated" {
  CLAUDE_STATUSLINE_HOST=abcdefghijklmnopqrstuvwxyz CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ abcdefghi…rstuvwxyz  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: follows the session name and leads the folder" {
  make_registry "$TEST_SID" extension-69
  make_git_repo
  CLAUDE_STATUSLINE_HOST=studio CLAUDE_STATUSLINE_SHOW=dir,host,session run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [ "$(plain)" = "@extension-69  ⌂ studio  $(basename "$TEST_GIT_REPO")/  ⌥ main  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: hidden when also listed in CLAUDE_STATUSLINE_HIDE" {
  CLAUDE_STATUSLINE_HOST=studio CLAUDE_STATUSLINE_SHOW=host CLAUDE_STATUSLINE_HIDE=host run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: the script asks scutil for the computer name, else uses the hostname" {
  [ -z "${STATUSLINE_BIN:-}" ] || skip "the binary reads files, not scutil"
  fake scutil 'echo "Studio A"'
  fake uname 'echo box.local'
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ Studio A  ✦ Opus 4.6  █░░░░ 25%" ]
  fake scutil 'echo "  ComputerName: not set" >&2; exit 1'
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "⌂ box  ✦ Opus 4.6  █░░░░ 25%" ]
}
