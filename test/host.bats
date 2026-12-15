#!/usr/bin/env bats

load 'helpers'

# Fakes lead PATH, so no test asks the real tailscale, rex, or system. By
# default Tailscale isn't running and the machine is box.local.
setup() {
  common_setup
  FAKES="$BATS_TEST_TMPDIR/bin"
  mkdir -p "$FAKES"
  PATH="$FAKES:$PATH"
  unset REX_SERVER CLAUDE_STATUSLINE_HOST
  fake tailscale 'exit 1'
  fake rex 'exit 1'
  fake uname 'echo box.local'
}

# Put a command named $1 on PATH that runs the shell code $2
fake() {
  printf '#!/bin/sh\n%s\n' "$2" > "$FAKES/$1"
  chmod +x "$FAKES/$1"
}

@test "host: off by default, and nothing is asked" {
  fake tailscale "touch '$BATS_TEST_TMPDIR/asked'"
  run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  [ ! -e "$BATS_TEST_TMPDIR/asked" ]
}

@test "host: shows the Tailscale name without the tailnet" {
  fake tailscale 'echo "{\"Self\":{\"HostName\":\"Box\",\"DNSName\":\"build-box.tail1234.ts.net.\"}}"'
  CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@build-box  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: shows the short hostname when Tailscale isn't running" {
  CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@box  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: shows the short hostname when Tailscale's answer has no name" {
  for answer in '' 'not json' '[]' '{}' '{"Self":null}' '{"Self":{"DNSName":""}}' '{"Self":{"DNSName":7}}'; do
    fake tailscale "echo '$answer'"
    CLAUDE_STATUSLINE_SHOW=host run run_sl
    [ "$status" -eq 0 ]
    [ "$(plain)" = "@box  ✦ Opus 4.6  █░░░░ 25%" ]
  done
}

@test "host: asks Rex for its Tailscale name, only inside Rex" {
  fake rex 'echo "{\"tailscale\":{\"dns_name\":\"studio-rex.tail1234.ts.net\"}}"'
  CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@box  ✦ Opus 4.6  █░░░░ 25%" ]
  REX_SERVER=unix:///rex.sock CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@studio-rex  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: the machine's own Tailscale name wins over Rex's" {
  fake tailscale 'echo "{\"Self\":{\"DNSName\":\"studio.tail1234.ts.net.\"}}"'
  fake rex 'echo "{\"tailscale\":{\"dns_name\":\"studio-rex.tail1234.ts.net\"}}"'
  REX_SERVER=unix:///rex.sock CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@studio  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: CLAUDE_STATUSLINE_HOST replaces the name, and nothing is asked" {
  fake tailscale "touch '$BATS_TEST_TMPDIR/asked'"
  CLAUDE_STATUSLINE_HOST=studio CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@studio  ✦ Opus 4.6  █░░░░ 25%" ]
  [ ! -e "$BATS_TEST_TMPDIR/asked" ]
  # It names the machine; CLAUDE_STATUSLINE_SHOW still turns it on
  CLAUDE_STATUSLINE_HOST=studio run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
  CLAUDE_STATUSLINE_HOST= CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@box  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: leads the session name" {
  make_registry "$TEST_SID" extension-69
  CLAUDE_STATUSLINE_SHOW=session,host run run_sl
  [ "$(plain)" = "@box  ⌂ extension-69  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: a long name is middle-truncated" {
  fake uname 'echo abcdefghijklmnopqrstuvwxyz'
  CLAUDE_STATUSLINE_SHOW=host run run_sl
  [ "$(plain)" = "@abcdefghi…rstuvwxyz  ✦ Opus 4.6  █░░░░ 25%" ]
}

@test "host: hidden when also listed in CLAUDE_STATUSLINE_HIDE" {
  CLAUDE_STATUSLINE_SHOW=host CLAUDE_STATUSLINE_HIDE=host run run_sl
  [ "$(plain)" = "✦ Opus 4.6  █░░░░ 25%" ]
}
