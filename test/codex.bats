#!/usr/bin/env bats

load 'helpers'

setup() {
  common_setup
  [ -n "${STATUSLINE_BIN:-}" ] || skip "Codex uses the binary's MCP server"
}

# Each input line is a statusline snapshot. All reads share one server.
read_footer() {
  jq --unbuffered -c '{jsonrpc:"2.0", id:input_line_number, method:"resources/read",
    params:{uri:"ui://claude-code-statusline/footer",
            _meta:{"com.openai/codex-statusline-state":.}}}' |
    sh "$SCRIPT" --codex |
    jq -r 'def text: if type == "string" then . elif . == null then ""
      else (if .type == "row" then "  " elif .type == "col" then " / " else "" end) as $sep
        | [.children[] | text] | join($sep) end;
      "\(.id) \(.result.contents[0].text | fromjson | text)"'
}

@test "codex: discover the provider and ignore notifications" {
  run sh "$SCRIPT" --codex <<'JSON'
{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"ping"}
JSON
  [ "$status" -eq 0 ]
  [ "${#lines[@]}" -eq 3 ]
  jq -es 'map(.id) == [1,2,3] and .[0].result.capabilities.resources == {} and .[2].result == {} and
    .[1].result.tools[0]._meta["openai/ui"].entrypoints ==
    [{"type":"statusline","resourceUri":"ui://claude-code-statusline/footer"}]' <<<"$output"
}

@test "codex: list and describe the footer and reject unknown names" {
  run sh "$SCRIPT" --codex <<'JSON'
{"jsonrpc":"2.0","id":1,"method":"resources/list"}
{"jsonrpc":"2.0","id":2,"method":"resources/templates/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"statusline"}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"missing"}}
{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ui://missing"}}
JSON
  [ "$status" -eq 0 ]
  jq -es '.[0].result.resources[0] as $footer |
    $footer.uri == "ui://claude-code-statusline/footer" and $footer.mimeType == "application/json" and
    .[1].result.resourceTemplates == [] and (.[2].result.content[0].text | contains($footer.uri)) and
    .[3].error.code == -32602 and .[4].error.code == -32602' <<<"$output"
}

@test "codex: equivalent Claude and Codex data give the same two rows" {
  export CLAUDE_STATUSLINE_SHOW=cost
  run sh "$SCRIPT" <<'JSON'
{"model":{"display_name":"Fable 5"},"context_window":{"used_percentage":10,"total_input_tokens":100000},"cost":{"total_cost_usd":1.23},"rate_limits":{"five_hour":{"used_percentage":80,"resets_at":1}}}
JSON
  [ "$status" -eq 0 ]
  local claude
  claude=$(plain)
  [ "$claude" = $'✦ Fable 5  ▒░░░░ 10%  $1.23\n5h 80% 0s' ]

  run read_footer <<'JSON'
{"thread":{"model":{"display_name":"Fable 5"},"usage":{"context":{"used_tokens":100000,"context_window_size":1000000},"cost":{"total_cost_usd":1.23}}},"account":{"rate_limits":[{"limit_id":"codex","primary_limit":{"used_percent":80,"window_minutes":300,"resets_at":1}}]}}
JSON
  [ "$status" -eq 0 ]
  # Bash 3.2 keeps the backslash when a slash is escaped inline.
  local separator=' / '
  [ "$output" = "1 ${claude/$'\n'/$separator}" ]
}

@test "codex: throughput follows the displayed thread across reads" {
  export CLAUDE_STATUSLINE_HIDE=model
  run read_footer <<'JSON'
{"thread":{"id":"a","usage":{"total":{"total_input_tokens":10000,"cache_read_input_tokens":9000,"output_tokens":500}}}}
{"thread":{"id":"b","usage":{"total":{"total_input_tokens":100,"cache_read_input_tokens":0,"output_tokens":50}}}}
{"thread":{"id":"a","usage":{"total":{"total_input_tokens":14000,"cache_read_input_tokens":12000,"output_tokens":1000}}}}
JSON
  [ "$output" = $'1 \n2 \n3 ϟ 1.5k tpm' ]
}

@test "codex: a GPT model's name keeps only its first hyphen" {
  run read_footer <<'JSON'
{"thread":{"model":{"display_name":"GPT-6.3-Astra"}}}
{"thread":{"model":{"display_name":"GPT-6.1 Terra"}}}
{"thread":{"model":{"display_name":"GPT-5.5"}}}
{"thread":{"model":{"display_name":"my-local-model"}}}
JSON
  [ "$output" = $'1 ✦ GPT-6.3 Astra\n2 ✦ GPT-6.1 Terra\n3 ✦ GPT-5.5\n4 ✦ my-local-model' ]
}

@test "codex: effort and Fast mode are off by default" {
  local thread='{"thread":{"model":{"display_name":"gpt-test","reasoning_level":"high","service_tier":"priority"}}}'
  run read_footer <<<"$thread"
  [ "$output" = '1 ✦ gpt-test' ]
  CLAUDE_STATUSLINE_SHOW=effort CLAUDE_STATUSLINE_HIDE=effort run read_footer <<<"$thread"
  [ "$output" = '1 ✦ gpt-test' ]
  # Without the model, they stand on their own
  CLAUDE_STATUSLINE_SHOW=effort CLAUDE_STATUSLINE_HIDE=model run read_footer <<<"$thread"
  [ "$output" = '1 high fast' ]
}

@test "codex: show effort and speed, distinguish missing context from zero" {
  export CLAUDE_STATUSLINE_SHOW=effort
  run read_footer <<'JSON'
{"thread":{"model":{"display_name":"gpt-test","reasoning_level":"high","service_tier":"priority"},"usage":{"context":{}}}}
{"thread":{"model":{"display_name":"gpt-test","service_tier":"standard"},"usage":{"context":{"used_percentage":0}}}}
JSON
  [ "$output" = $'1 ✦ gpt-test high fast\n2 ✦ gpt-test  ░░░░░ 0%' ]
}

@test "codex: 100% context is where Codex compacts, 90% of the model's window" {
  export CLAUDE_STATUSLINE_HIDE=model
  # Codex reports 95% of a 272k window; it compacts at 244.8k
  run read_footer <<'JSON'
{"thread":{"usage":{"context":{"used_tokens":122400,"context_window_size":258400,"used_percentage":45}}}}
{"thread":{"usage":{"context":{"used_tokens":244800,"context_window_size":258400,"used_percentage":94}}}}
{"thread":{"usage":{"context":{"used_tokens":258400,"context_window_size":258400,"used_percentage":100}}}}
JSON
  [ "$output" = $'1 ██▒░░ 50%\n2 █████ 100%\n3 █████ 100%' ]
}

@test "codex: a lower token limit in Codex's config moves 100% context" {
  export CLAUDE_STATUSLINE_HIDE=model
  local usage='"thread":{"usage":{"context":{"used_tokens":100000,"context_window_size":258400}}}'
  mkdir -p "$CODEX_HOME"
  printf 'model_auto_compact_token_limit = 200_000 # early\n[tui]\nx = 1\n' > "$CODEX_HOME/config.toml"
  run read_footer <<<"{$usage}"
  [ "$output" = '1 ██▒░░ 50%' ]
  # The selected profile wins
  echo 'model_auto_compact_token_limit = 125000' > "$CODEX_HOME/work.config.toml"
  run read_footer <<<"{\"config\":{\"profile\":\"work\"},$usage}"
  [ "$output" = '1 ████░ 80%' ]
  # Codex caps a higher limit at 90% of the model's window
  echo 'model_auto_compact_token_limit = 900000' > "$CODEX_HOME/config.toml"
  run read_footer <<<"{$usage}"
  [ "$output" = '1 ██░░░ 40%' ]
  # Compacting after a turn, at a percentage of the reported size
  echo 'model_post_turn_compact_threshold_percent = 50' > "$CODEX_HOME/config.toml"
  run read_footer <<<"{$usage}"
  [ "$output" = '1 ███▓░ 77%' ]
  # Counted from a prefix Codex doesn't size, or unreadable: the default
  printf 'model_auto_compact_token_limit = 125000\nmodel_auto_compact_token_limit_scope = "body_after_prefix"\n' > "$CODEX_HOME/config.toml"
  run read_footer <<<"{$usage}"
  [ "$output" = '1 ██░░░ 40%' ]
  echo 'model_auto_compact_token_limit = = 125000' > "$CODEX_HOME/config.toml"
  run read_footer <<<"{$usage}"
  [ "$output" = '1 ██░░░ 40%' ]
}

@test "codex: optional indicators, computed context and settings" {
  export CLAUDE_STATUSLINE_SHOW=session,cost
  export CLAUDE_STATUSLINE_HIDE=session
  run read_footer <<'JSON'
{"thread":{"name":"hidden","model":{"display_name":"gpt-test","reasoning_level":"high","service_tier":"fast"},"usage":{"cost":{"total_credits":12.4,"total_cost_usd":1.235},"context":{"used_tokens":168000,"context_window_size":400000},"total":{"total_input_tokens":1000,"cache_read_input_tokens":940}}}}
JSON
  [ "$output" = '1 ✦ gpt-test  ██░░░ 44%  $1.24' ]
}

@test "codex: dir names a worktree's main checkout once Git has been read" {
  make_git_repo
  make_worktree review-pass -b fix/tpm
  export CLAUDE_STATUSLINE_SHOW=dir CLAUDE_STATUSLINE_HIDE=diff,pr,model
  local request
  request=$(jq -cn --arg cwd "$TEST_WORKTREE" '{thread:{workspace:{cwd:$cwd}}}')
  local out="$BATS_TEST_TMPDIR/footer"
  : > "$out"
  # Keep reading until the scan is in, for longer than Git may take
  for _ in $(seq 1 150); do
    printf '%s\n' "$request"
    if grep -q 'fix/tpm' "$out"; then break; fi
    sleep 0.1
  done | read_footer > "$out"
  [ "$(head -1 "$out")" = "1 review-pass/" ]
  [[ "$(tail -1 "$out")" == *" $(basename "$TEST_GIT_REPO")/  ⧉ review-pass fix/tpm" ]] || false
}

@test "codex: ignore removed indicators in older settings" {
  export CLAUDE_STATUSLINE_SHOW=permissions,profile,state,tokens,credits,cache-hit
  export CLAUDE_STATUSLINE_HIDE=model
  run read_footer <<'JSON'
{"config":{"profile":"work"},"thread":{"permissions":{"display_name":"workspace-write"},"agent":{"state":"waiting"},"usage":{"context":{"used_tokens":168000,"context_window_size":400000}}}}
JSON
  [ "$output" = '1 ██░░░ 44%' ]
}

@test "codex: use the displayed service tier" {
  export CLAUDE_STATUSLINE_HIDE=model
  export CLAUDE_STATUSLINE_SHOW=effort
  run read_footer <<'JSON'
{"thread":{"model":{"service_tier":"priority","service_tier_display_name":"Ultra Fast"}}}
{"thread":{"model":{"service_tier":"priority","service_tier_display_name":"Standard"}}}
{"thread":{"model":{"service_tier":"ultrafast"}}}
JSON
  [ "$output" = $'1 ultrafast\n2 \n3 ultrafast' ]
}

@test "codex: strip controls from thread names and skip oversized names before truncation" {
  export CLAUDE_STATUSLINE_SHOW=session
  run read_footer < <(jq -cn '("my\u001b[0m\u202ethread", ("x" * 16385)) | {thread:{name:.,model:{display_name:"gpt-test"}}}')
  [ "$output" = $'1 @my[0mthread  ✦ gpt-test\n2 ✦ gpt-test' ]
}

@test "codex: show the host after the thread name" {
  export CLAUDE_STATUSLINE_SHOW=session,host CLAUDE_STATUSLINE_HOST=studio
  run read_footer <<<'{"thread":{"name":"fix","model":{"display_name":"gpt-test"}}}'
  [ "$output" = '1 @fix  ⌂ studio  ✦ gpt-test' ]
}

@test "codex: draw Nerd Font icons when asked" {
  export CLAUDE_STATUSLINE_ICONS=nerd CLAUDE_STATUSLINE_SHOW=host CLAUDE_STATUSLINE_HOST=studio
  run read_footer <<<'{"thread":{"model":{"display_name":"gpt-test"}}}'
  local logo model
  case $(uname -s) in
    Darwin) logo=$(printf '\363\260\200\265') ;; # md-apple
    *) logo=$(printf '\363\260\214\275') ;;      # md-linux
  esac
  model=$(printf '\363\260\253\242\302\240') # md-star_four_points, then a no-break space
  [ "$output" = "1 $logo studio  ${model}gpt-test" ]
}

@test "codex: skip oversized workspace paths before truncation" {
  export CLAUDE_STATUSLINE_SHOW=dir
  export CLAUDE_STATUSLINE_HIDE=branch,diff,pr
  run read_footer < <(jq -cn '("/repo", ("/" + ("x" * 16385))) | {thread:{workspace:{cwd:.}}}')
  [ "$output" = $'1 repo/  ✦ unknown\n2 ✦ unknown' ]
}

@test "codex: refresh the PR in the background and bound failed check names" {
  make_git_repo feature
  export CLAUDE_STATUSLINE_HIDE=diff,model
  export FAKE_GH="$BATS_TEST_TMPDIR/gh"
  mkdir -p "$FAKE_GH"
  jq -n '{number:7,url:"https://github.com/o/r/pull/7",state:"OPEN",
    statusCheckRollup:[{name:("x" * 16385),status:"COMPLETED",conclusion:"FAILURE"}]}' > "$FAKE_GH/active.json"
  local request i
  request=$(jq -cn --arg cwd "$TEST_GIT_REPO" '{thread:{workspace:{cwd:$cwd}}}')
  # Keep one server alive through both the Git scan and its detached PR lookup.
  run read_footer < <(
    for i in $(seq 1 100); do
      printf '%s\n' "$request"
      sleep 0.05
      # Ignore the temporary file until the child renames it into place.
      if [ -s "$(find "$XDG_CACHE_HOME/claude-code-statusline/pr" -type f ! -name '*.*' 2>/dev/null)" ]; then
        break
      fi
    done
    printf '%s\n' "$request"
  )
  [[ "$output" == *"⌥ feature / #7 a check failed" ]] || false
  [ "$(cat "$FAKE_GH/calls")" = "active checks" ]
}

@test "codex: omit other allowances and keep a warning without a reset time" {
  export CLAUDE_STATUSLINE_HIDE=model
  run read_footer <<'JSON'
{"account":{"rate_limits":[{"limit_id":"other","primary_limit":{"used_percent":99,"window_minutes":300,"resets_at":1000}}]}}
{"account":{"rate_limits":[{"limit_id":"codex","primary_limit":{"used_percent":99,"window_minutes":300,"resets_at":null}}]}}
JSON
  [ "$output" = $'1 \n2 5h 99%' ]
}
