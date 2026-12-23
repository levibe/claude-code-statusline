#!/bin/sh
# Render README screenshots of statusline.sh in the style of Claude Code
# running inside Cursor's terminal (Cursor Dark theme, Menlo 13px).
#
# Each case feeds a hand-built JSON payload to statusline.sh, converts the
# ANSI output to HTML, and screenshots it at 2x with headless Chrome. The
# `everything` and `icons-worktree` cases run the release binary instead,
# since only it shows the pull request. All but `icons-off` use Nerd Font icons.
#
# Usage: screenshots/generate.sh [case ...]     (all cases when none given)
# Env:   CHROME=/path/to/chrome to override browser detection
#        NERD_FONT=/path/to/SymbolsNerdFontMono-Regular.ttf for the
#          icons (default: downloaded from the Nerd Fonts releases)
#        STATUSLINE_BIN=/path/to/binary (default: build target/release/claude-code-statusline)

set -eu

here=$(cd "$(dirname "$0")" && pwd)
script="$here/../statusline.sh"
bin=${STATUSLINE_BIN:-$here/../target/release/claude-code-statusline}
out_dir="$here"

# ─── Browser ───

chrome=${CHROME:-}
if [ -z "$chrome" ]; then
  for c in "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
           "/Applications/Chromium.app/Contents/MacOS/Chromium" \
           google-chrome chromium chromium-browser; do
    if [ -x "$c" ] || command -v "$c" >/dev/null 2>&1; then chrome=$c; break; fi
  done
fi
[ -n "$chrome" ] || { echo "no Chrome or Chromium found; set CHROME=/path/to/chrome" >&2; exit 1; }

# ─── Fixtures ───

# What the statusline reads from the environment, so the developer's shell (a
# 24-bit-color terminal, Rex, their own settings) doesn't leak into the PNGs.
# Each case sets its own below. Mirrors test/helpers.bash.
unset CLAUDE_STATUSLINE_HIDE CLAUDE_STATUSLINE_ICONS TERM_PROGRAM
# Every render uses the 24-bit colors
export COLORTERM=truecolor

tmp=$(mktemp -d "${TMPDIR:-/tmp}/statusline-screenshots-XXXXXX")
trap 'rm -rf "$tmp"; rm -f /tmp/claude-code-statusline-*-screenshot-*' EXIT

git_q() { git -c user.name=screenshot -c user.email=screenshot@example.com -c commit.gpgsign=false "$@"; }

# Main checkout on `main` with +121 -8 uncommitted (21 tracked lines added,
# 8 removed, plus a 100-line untracked file).
repo="$tmp/app"
git_q init -q -b main "$repo"
seq 1 40 | sed 's/^/line /' > "$repo/app.js"
git_q -C "$repo" add -A
git_q -C "$repo" commit -q -m init
{ seq 9 40 | sed 's/^/line /'; seq 1 21 | sed 's/^/new /'; } > "$repo/app.js"
seq 1 100 | sed 's/^/util /' > "$repo/util.js"

# Linked worktree on a feature branch with +48 -12.
wt="$tmp/worktree"
git_q -C "$repo" worktree add -q -b 32-cache-countdown "$wt"
{ seq 13 40 | sed 's/^/line /'; seq 1 48 | sed 's/^/new /'; } > "$wt/app.js"

# ─── ANSI → HTML ───

# Cursor Dark terminal palette (theme-cursor/themes/cursor-dark-color-theme.json)
palette="#242424 #fc6b83 #3fa266 #d2943e #81a1c1 #b48ead #88c0d0 #f0f0f0 \
#f0f0f099 #fc6b83 #70b489 #f1b467 #87a6c4 #b48ead #88c0d0 #ffffff"

ansi_to_html() {
  LC_ALL=C awk -v palette="$palette" '
    BEGIN {
      split(palette, PAL, " ")
      re = "\033\\[[0-9;]*m"
      fg = ""; dim = 0
    }
    function esc(s) { gsub(/&/, "\\&amp;", s); gsub(/</, "\\&lt;", s); gsub(/>/, "\\&gt;", s); return s }
    function xterm(n,  r, g, b, c) {
      if (n < 16) return PAL[n + 1]
      if (n >= 232) { c = 8 + (n - 232) * 10; return sprintf("#%02x%02x%02x", c, c, c) }
      n -= 16; r = int(n / 36); g = int((n % 36) / 6); b = n % 6
      return sprintf("#%02x%02x%02x", r ? r * 40 + 55 : 0, g ? g * 40 + 55 : 0, b ? b * 40 + 55 : 0)
    }
    # Shade blocks become CSS-drawn cells (class b1..b4) so they match the
    # dot lattices xterm.js draws for them instead of a fallback font glyph.
    # The UTF-8 bytes are written as octal escapes, which every POSIX awk
    # accepts (mawk does not understand \x hex escapes).
    function span(text,  t) {
      if (text == "") return ""
      t = esc(text)
      gsub("\342\226\221", "<i class=\"b1\"></i>", t)
      gsub("\342\226\222", "<i class=\"b2\"></i>", t)
      gsub("\342\226\223", "<i class=\"b3\"></i>", t)
      gsub("\342\226\210", "<i class=\"b4\"></i>", t)
      # Nerd Font icons (plane-15 private use), sized to terminal cells
      gsub("\363[\200-\277][\200-\277][\200-\277]", "<i class=\"nf\">&</i>", t)
      return "<span style=\"color:" (fg == "" ? "#f0f0f0" : fg) (dim ? ";opacity:.5" : "") "\">" t "</span>"
    }
    {
      # Drop OSC 8 links; the text between them stays
      line = $0; out = ""
      gsub("\033\\]8;;[^\007]*\007", "", line)
      while (match(line, re)) {
        out = out span(substr(line, 1, RSTART - 1))
        seq = substr(line, RSTART + 2, RLENGTH - 3)
        line = substr(line, RSTART + RLENGTH)
        n = split(seq, p, ";")
        if (n == 0) { fg = ""; dim = 0 }
        for (i = 1; i <= n; i++) {
          c = p[i] + 0
          if (c == 0) { fg = ""; dim = 0 }
          else if (c == 2) dim = 1
          else if (c >= 30 && c <= 37) fg = PAL[c - 30 + 1]
          else if (c >= 90 && c <= 97) fg = PAL[c - 90 + 9]
          else if (c == 38 && p[i + 1] == 5) { fg = xterm(p[i + 2] + 0); i += 2 }
          else if (c == 38 && p[i + 1] == 2) { fg = sprintf("#%02x%02x%02x", p[i + 2], p[i + 3], p[i + 4]); i += 4 }
        }
      }
      print out span(line)
    }'
}

# ─── Rendering ───

# Geometry matches a Claude Code prompt box in Cursor at 1x: 685px wide (or
# $WIDTH, for a line that needs more), 100px tall for a one-line statusline,
# plus 18px per extra line.
render() {
  name=$1; cwd=$2; sid="screenshot-$name"
  rm -f /tmp/claude-code-statusline-*-"$sid" /tmp/claude-code-statusline-*-"$sid".restart

  # Throughput: the session is 60s old and the payload carries TPM tokens, so
  # the segment reads exactly $TPM. The tokens are given both as payload totals
  # and as one assistant message in a transcript, covering the script before
  # and after it switched to reading the transcript. The message carries a
  # non-zero input context because the script drops zero-usage entries (Claude
  # Code writes those after API errors); only its output counts toward the rate.
  transcript="$tmp/transcripts/$name.jsonl"
  mkdir -p "$tmp/transcripts"
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"msg_%s","usage":{"input_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":1000,"output_tokens":%s}}}\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%S.000Z)" "$name" "$TPM" > "$transcript"

  now=$(date +%s)
  json=$(jq -n \
    --arg cwd "$cwd" --arg sid "$sid" --arg model "$MODEL" --arg transcript "$transcript" \
    --argjson used "$USED" --argjson ctx "$CTX" --argjson tpm "$TPM" --argjson now "$now" \
    --arg rl5 "$RL5" --arg rl5_in "$RL5_IN" --arg rl7 "$RL7" --arg rl7_in "$RL7_IN" \
    --arg cache "$CACHE" --arg cache_in "$CACHE_IN" --arg cost "$COST" --arg effort "$EFFORT" --argjson fast "$FAST" '
    { cwd: $cwd, session_id: $sid, transcript_path: $transcript, model: { display_name: $model },
      context_window: { used_percentage: $used, context_window_size: $ctx,
                        total_input_tokens: $tpm, total_output_tokens: 0 },
      cost: { total_duration_ms: 60000 } }
    | if $fast then .fast_mode = true else . end
    | if $effort != "" then .effort.level = $effort else . end
    | if $cost != "" then .cost.total_cost_usd = ($cost | tonumber) else . end
    | if $rl5 != "" then .rate_limits.five_hour = { used_percentage: ($rl5 | tonumber), resets_at: ($now + ($rl5_in | tonumber)) } else . end
    | if $rl7 != "" then .rate_limits.seven_day = { used_percentage: ($rl7 | tonumber), resets_at: ($now + ($rl7_in | tonumber)) } else . end
    | if $cache != "" then .prompt_cache = { warm: ($cache == "warm"), expires_at: ($now + ($cache_in | tonumber)) } else . end')

  # The session's name, from a registry of its own rather than yours
  mkdir -p "$tmp/config/sessions"
  rm -f "$tmp/config/sessions/"*.json
  if [ -n "$SESSION" ]; then
    printf '{"pid":1,"sessionId":"%s","name":"%s","updatedAt":1}' "$sid" "$SESSION" > "$tmp/config/sessions/1.json"
  fi

  # Run from $cwd like Claude Code does, so untracked paths resolve.
  ansi=$(cd "$cwd" && printf '%s' "$json" | CLAUDE_STATUSLINE_SHOW="$SHOW" \
    CLAUDE_STATUSLINE_NO_UPDATE=1 XDG_CACHE_HOME="$tmp/cache" CLAUDE_CONFIG_DIR="$tmp/config" \
    CLAUDE_STATUSLINE_ICONS="${ICONS:-plain}" CLAUDE_STATUSLINE_HOST="$HOST" statusline)
  lines=$(printf '%s\n' "$ansi" | wc -l | tr -d ' ')
  height=$((100 + (lines - 1) * 18))
  html="$tmp/$name.html"
  font=""
  if [ -n "$ICONS" ]; then
    font_file=$(nerd_font)
    [ -r "$font_file" ] || { echo "can't read the Nerd Font: $font_file" >&2; exit 1; }
    font=$(base64 < "$font_file" | tr -d '\n')
  fi

  {
    cat <<'EOF'
<!doctype html>
<meta charset="utf-8">
<style>
  html, body { margin: 0; background: transparent; }
  .card { box-sizing: border-box; width: 685px; padding: 22px 22px 19px; background: #141414;
          border-radius: 8px; font: 13px/18px Menlo, "Symbols Nerd Font Mono", Monaco, monospace; color: #f0f0f0; }
  .rule { border-top: 1px solid #808080; }
  .prompt { padding: 8px 0 8px 1px; line-height: 17px; color: #999; }
  /* A Nerd Font icon is wider than a cell; Ghostty-based terminals let it run
     into the space after it, so take that much back. (An inline-block cell
     makes Chrome drop the Apple logo.) Terminals center it in the cell, where
     the browser would sit it on the baseline. */
  .nf { font-style: normal; font-size: 0.85em; letter-spacing: -0.3em; vertical-align: 0.15em; }
  .cursor { display: inline-block; width: 8px; height: 17px; vertical-align: -4px; background: #e4e4e4; }
  .status { margin: 0; padding: 6px 0 0 20px; white-space: pre; font: inherit; }
  /* Context bar cells, masked with the xterm.js shade patterns at device pixels (2x). */
  .b1, .b2, .b3, .b4 { display: inline-block; width: 8px; height: 17px; vertical-align: -4px; background: currentColor; }
  .b1 { -webkit-mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4' shape-rendering='crispEdges'><rect width='1' height='1'/><rect x='2' y='2' width='1' height='1'/></svg>") 0 0/2px 2px;
        mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4' shape-rendering='crispEdges'><rect width='1' height='1'/><rect x='2' y='2' width='1' height='1'/></svg>") 0 0/2px 2px; }
  .b2 { -webkit-mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='2' height='4' shape-rendering='crispEdges'><rect width='1' height='1'/><rect x='1' y='2' width='1' height='1'/></svg>") 0 0/1px 2px;
        mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='2' height='4' shape-rendering='crispEdges'><rect width='1' height='1'/><rect x='1' y='2' width='1' height='1'/></svg>") 0 0/1px 2px; }
  .b3 { -webkit-mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='2' height='4' shape-rendering='crispEdges'><rect x='1' width='1' height='1'/><rect y='1' width='2' height='1'/><rect y='2' width='1' height='1'/><rect y='3' width='2' height='1'/></svg>") 0 0/1px 2px;
        mask: url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='2' height='4' shape-rendering='crispEdges'><rect x='1' width='1' height='1'/><rect y='1' width='2' height='1'/><rect y='2' width='1' height='1'/><rect y='3' width='2' height='1'/></svg>") 0 0/1px 2px; }
</style>
<div class="card">
  <div class="rule"></div>
  <div class="prompt">&#10095; <span class="cursor"></span></div>
  <div class="rule"></div>
EOF
    # Before the line, so Chrome lays out its icons with the font loaded
    [ "$WIDTH" = 685 ] || printf '  <style>.card { width: %spx; }</style>\n' "$WIDTH"
    if [ -n "$ICONS" ]; then
      printf '  <style>@font-face { font-family: "Symbols Nerd Font Mono"; src: url(data:font/ttf;base64,%s); }</style>\n' "$font"
    fi
    printf '  <pre class="status">\n'
    printf '%s\n' "$ansi" | ansi_to_html
    printf '</pre>\n</div>\n'
  } > "$html"

  screenshot "$html" "$out_dir/$name.png" "$height"
  echo "$name.png"
}

# The Nerd Font for icon cases: $NERD_FONT, else the symbols-only font from
# the latest Nerd Fonts release, downloaded once
nerd_font() {
  if [ -n "${NERD_FONT:-}" ]; then printf '%s' "$NERD_FONT"; return; fi
  font="$tmp/nerd/SymbolsNerdFontMono-Regular.ttf"
  if [ ! -s "$font" ]; then
    mkdir -p "$tmp/nerd"
    curl -fsSL --max-time 60 -o "$tmp/nerd/symbols.zip" https://github.com/ryanoasis/nerd-fonts/releases/latest/download/NerdFontsSymbolsOnly.zip
    unzip -q -o "$tmp/nerd/symbols.zip" SymbolsNerdFontMono-Regular.ttf -d "$tmp/nerd"
  fi
  printf '%s' "$font"
}

# Headless Chrome reports the write on stderr but does not always exit
# afterwards on macOS, so wait for the report and then stop it ourselves.
screenshot() {
  html=$1; png=$2; height=$3; log="$tmp/chrome.log"
  rm -f "$png"
  "$chrome" --headless=new --disable-gpu --no-first-run --no-default-browser-check \
    --user-data-dir="$tmp/chrome" --hide-scrollbars --default-background-color=00000000 \
    --force-device-scale-factor=2 --window-size="$WIDTH","$height" \
    --screenshot="$png" "file://$html" >"$log" 2>&1 &
  pid=$!
  i=0
  while ! grep -q 'written to file' "$log" 2>/dev/null; do
    i=$((i + 1))
    if [ "$i" -gt 150 ] || ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.2
  done
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  [ -s "$png" ] || { echo "screenshot failed for $png; see $log" >&2; cat "$log" >&2; exit 1; }
}

# ─── Cases ───

# Reset offsets sit mid-minute so the script's own clock read cannot round
# a countdown down across a boundary.
reset_case() {
  MODEL="Fable 5.2"; USED=8; CTX=200000; TPM=503
  RL5=""; RL5_IN=0; RL7=""; RL7_IN=0; CACHE=""; CACHE_IN=0; COST=""; SHOW=""; EFFORT=""; FAST=false
  BIN=""; ICONS=nerd; SESSION=""; HOST=""; WIDTH=685
}

# The case's statusline: the binary when it set BIN, else the script
statusline() { if [ -n "$BIN" ]; then "$BIN"; else sh "$script"; fi; }

# Seed the binary's cache with the pull request for branch $2 in $1, as its
# background lookup would have written it from `gh pr view`
# Pull request #$3 for branch $2 in checkout $1: checks running 3/5, or with
# $4=ready, all passed and ready to merge
seed_pr() {
  pr_key=$(printf '%s\0%s' "$1" "$2" | shasum -a 256 | cut -c1-16)
  mkdir -p "$tmp/cache/claude-code-statusline/pr"
  passed='{"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS"}'
  running='{"__typename":"CheckRun","name":"test","status":"IN_PROGRESS","conclusion":""}'
  if [ "${4:-}" = ready ]; then last=$passed; merge=CLEAN; else last=$running; merge=BLOCKED; fi
  printf '{"number":%s,"url":"https://github.com/you/app/pull/%s","headRefName":"%s","state":"OPEN","isDraft":false,"mergeable":"MERGEABLE","reviewDecision":"","mergeStateStatus":"%s","statusCheckRollup":[%s,%s,%s,%s,%s],"asked":null}' \
    "$3" "$3" "$2" "$merge" "$passed" "$passed" "$passed" "$last" "$last" \
    > "$tmp/cache/claude-code-statusline/pr/$pr_key"
}

run_case() {
  case $1 in
    default)      # calm session: branch, small diff, low context
      reset_case
      render default "$repo" ;;
    context)      # context climbing and high throughput
      reset_case; USED=78; TPM=12300
      render context "$repo" ;;
    rate-limits)  # second line: 5h and 7d windows with countdowns
      reset_case; USED=34; TPM=4800
      RL5=62; RL5_IN=8070; RL7=81; RL7_IN=277230
      render rate-limits "$repo" ;;
    cache)        # prompt cache about to go cold
      reset_case; USED=41; TPM=2100; CACHE=warm; CACHE_IN=270
      render cache "$repo" ;;
    cache-cold)   # prompt cache expired
      reset_case; USED=41; CACHE=cold; CACHE_IN=-30
      render cache-cold "$repo" ;;
    worktree)     # linked worktree on a feature branch
      reset_case; USED=52; TPM=6700
      render worktree "$wt" ;;
    everything)   # every indicator, off by default or not
      reset_case; USED=91; TPM=24000; COST=4.87; MODEL="Opus 5.6"; EFFORT=high; FAST=true
      SESSION=search-fix; HOST=studio; SHOW=session,host,dir,effort,cost; WIDTH=930
      RL5=88; RL5_IN=3330; RL7=54; RL7_IN=190830; CACHE=warm; CACHE_IN=90
      # A copy dated in the past, so it doesn't read as just installed and
      # end line 2 with the update note
      cp "$bin" "$tmp/statusline"; touch -t 200001010000 "$tmp/statusline"
      BIN=$tmp/statusline
      # A feature branch with a pull request, 2 commits to push and 1 to pull
      # against a local "up" branch; undone after, so cases run later render
      # from the same repo as before
      git_q -C "$repo" checkout -q -b 56-search
      seed_pr "$repo" 56-search 57
      git_q -C "$repo" branch -q -f up
      git_q -C "$repo" branch -q -u up
      git_q -C "$repo" commit -q --allow-empty -m "push 1"
      git_q -C "$repo" commit -q --allow-empty -m "push 2"
      git_q -C "$repo" update-ref refs/heads/up "$(git_q -C "$repo" commit-tree -p up -m "pull 1" "up^{tree}")"
      render everything "$repo"
      # The seeded cache is the binary's private format; if it no longer
      # matches, the pull request drops out of the picture without an error
      case $ansi in *"#57 checks running 3/5"*) ;; *) echo "everything.png has no pull request; update seed_pr" >&2; exit 1 ;; esac
      git_q -C "$repo" branch -q --unset-upstream
      git_q -C "$repo" reset -q --soft HEAD~2
      git_q -C "$repo" checkout -q main
      git_q -C "$repo" branch -q -D up 56-search ;;
    icons-off | icons-on) # session, host and folder, with plain glyphs or Nerd Font icons
      reset_case; USED=34; TPM=4800; SESSION=search-fix; HOST=studio; SHOW=session,host,dir
      [ "$1" = icons-off ] && ICONS=""
      WIDTH=760
      render "$1" "$repo" ;;
    icons-worktree) # a linked worktree with Nerd Font icons, running hot, its PR ready
      reset_case; USED=67; TPM=12400; SHOW=dir; RL7=38; RL7_IN=301000
      WIDTH=760
      cp "$bin" "$tmp/statusline"; touch -t 200001010000 "$tmp/statusline"
      BIN=$tmp/statusline
      seed_pr "$wt" 32-cache-countdown 33 ready
      render icons-worktree "$wt"
      case $ansi in *"#33 ready to merge"*) ;; *) echo "icons-worktree.png has no pull request; update seed_pr" >&2; exit 1 ;; esac ;;
    *) echo "unknown case: $1" >&2; exit 1 ;;
  esac
}

if [ $# -eq 0 ]; then
  set -- default context rate-limits cache cache-cold worktree everything icons-off icons-on icons-worktree
fi
# Check the binary before any PNG is rewritten
case " $* " in *" everything "* | *" icons-worktree "*)
  if [ -z "${STATUSLINE_BIN:-}" ]; then (cd "$here/.." && cargo build --release -q); fi
  [ -x "$bin" ] || { echo "no binary at $bin" >&2; exit 1; } ;;
esac
for c in "$@"; do run_case "$c"; done
