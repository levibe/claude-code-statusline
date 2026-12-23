#!/bin/sh
# Line 1: @name (opt-in)  ⌂ host (opt-in)  dir/ (opt-in)  ⌥ branch ↑N ↓N  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN (opt-in)
# Line 2: 5h N% XhYm  7d N% XdYh  cache Nm   (rate limits shown when on pace / ≥75%; cache when ≤15m left or cold)

TPM_WINDOW_MS=300000     # 5 minutes
TPM_WINDOW_MIN_MS=60000  # floor: never divide a single early response by a few seconds
TPM_TAIL_BYTES=16777216  # bytes read from the end of each transcript file
MODEL_STATE_PREFIX="claude-code-statusline-model"
USAGE_STATE_PREFIX="claude-code-statusline-usage"
USAGE_FIRST_WINDOW_S=5   # seconds to show rate limits on first invocation
CACHE_SHOW_S=900         # show the prompt cache countdown at or below this many seconds left

# Colors are xterm 256-color indexes. Where the terminal takes 24-bit color,
# each is written as RGB, its index's standard one unless given: themes may
# restyle the 256-color palette (Rex softens every entry, so yellow and
# orange nearly meet), but they leave RGB alone.
case "${COLORTERM:-}" in truecolor|24bit) truecolor=1 ;; *) truecolor="" ;; esac

# Line 1's glyphs, as printf format text like the colors: Nerd Font icons
# with CLAUDE_STATUSLINE_ICONS=nerd and by default in Rex, which ships the
# font; plain Unicode otherwise, or with CLAUDE_STATUSLINE_ICONS=plain. The
# icons are Material Design's (Nerd Fonts 3.0 or later), written as UTF-8
# bytes since few editors can show them.
case "${CLAUDE_STATUSLINE_ICONS:-}" in
  nerd) nerd=1 ;;
  plain) nerd="" ;;
  *) nerd=""; [ "${TERM_PROGRAM:-}" = rex ] && nerd=1 ;;
esac
if [ -n "$nerd" ]; then
  host_glyph=''                      # the OS's logo, picked with the host's name
  folder_glyph='\363\260\211\226 '   # md-folder_outline, before the name
  folder_mark=''
  main_glyph='\363\260\230\254'      # md-source_branch
  worktree_glyph='\363\260\214\250'  # md-layers
  # md-star_four_points, then a no-break space: Rex draws an icon followed
  # by a plain space across two cells, and this square one would then touch
  # the name. One cell keeps it smaller, with a gap like the other icons'.
  model_glyph='\363\260\253\242\302\240'
  tpm_glyph='\363\261\220\213'       # md-lightning_bolt
else
  host_glyph='⌂'
  folder_glyph=''
  folder_mark='/'                    # after the name, as ls -F marks folders
  main_glyph='⌥'
  worktree_glyph='⧉'
  # Temporary: Rex draws ⧉ (missing from Menlo and SF Mono) from a fallback
  # font, wider than its cell, over the space that follows. Remove (here and
  # in src/render.rs) once Rex fits it to the cell.
  [ "${TERM_PROGRAM:-}" = rex ] && worktree_glyph='⧉ '
  model_glyph='✦ '
  tpm_glyph='ϟ'
fi

# def_color name index [faint] [r;g;b]: set $name to the escape for a foreground
# color, as printf format text. Assigns rather than prints so the palette
# costs no subshells. An r;g;b replaces the index's standard RGB when
# truecolor is on. The 6x6x6 cube starts at 16, the gray ramp at 232.
def_color() {
  _pre='\033['
  [ -n "${3:-}" ] && _pre='\033[2;'
  if [ -n "$truecolor" ] && [ -n "${4:-}" ]; then
    eval "$1=\"\${_pre}38;2;${4}m\""
  elif [ -n "$truecolor" ] && [ "$2" -ge 16 ]; then
    if [ "$2" -ge 232 ]; then
      _r=$((8 + 10 * ($2 - 232))); _g=$_r; _b=$_r
    else
      _i=$(($2 - 16))
      _r=$((_i / 36)); _g=$((_i / 6 % 6)); _b=$((_i % 6))
      _r=$(((_r > 0) * (55 + 40 * _r)))
      _g=$(((_g > 0) * (55 + 40 * _g)))
      _b=$(((_b > 0) * (55 + 40 * _b)))
    fi
    eval "$1=\"\${_pre}38;2;$_r;$_g;${_b}m\""
  else
    eval "$1=\"\${_pre}38;5;$2m\""
  fi
}

def_color dim 247
def_color red 203 '' '255;79;75'
def_color orange 208
def_color yellow 220 '' '247;220;59'
def_color yellow_green 148 '' '178;212;78'
def_color green 114 '' '118;219;120'
def_color cyan 116
def_color mauve 182
def_color blue 63 '' '91;139;255'
def_color violet 57 '' '104;65;255'
def_color pink 198
def_color white 255
def_color light 252
def_color countdown 249 faint '194;194;194'
reset="\033[0m"

# Helpers for rate limit display
fmt_countdown() {
  if [ "$1" -ge 86400 ] 2>/dev/null; then
    printf '%dd %dh' "$(($1 / 86400))" "$(($1 % 86400 / 3600))"
  elif [ "$1" -ge 3600 ] 2>/dev/null; then
    printf '%dh %dm' "$(($1 / 3600))" "$(($1 % 3600 / 60))"
  elif [ "$1" -ge 60 ] 2>/dev/null; then
    printf '%dm' "$(($1 / 60))"
  else
    printf '%ds' "$1"
  fi
}

usage_color() {
  if [ "$1" -ge 90 ] 2>/dev/null; then printf '%s' "$red"
  elif [ "$1" -ge 75 ] 2>/dev/null; then printf '%s' "$orange"
  elif [ "$1" -ge 50 ] 2>/dev/null; then printf '%s' "$yellow"
  else printf '%s' "$dim"
  fi
}

usage_value_color() {
  if [ "$1" -ge 50 ] 2>/dev/null; then usage_color "$1"
  else printf '%s' "$white"
  fi
}

# should_show_window pct_raw reset_at window_seconds first_usage
# Prints two lines (pct_int, remaining) if the window should be shown,
# or nothing (empty output) otherwise.  Uses _now from caller scope.
should_show_window() {
  _pct=$1; _reset=$2; _window=$3; _first=$4
  _pct_int=${_pct%%.*}
  _pct_int=${_pct_int:-0}
  _remaining=$((_reset - _now))
  [ "$_remaining" -lt 0 ] 2>/dev/null && _remaining=0

  case "$_pct" in
    *.*)
      _i=${_pct%%.*}; _f=${_pct#*.}; _d=${_f%"${_f#?}"}
      _pct_x10=$(( (${_i:-0} * 10) + ${_d:-0} ))
      ;;
    *)
      _pct_x10=$(( ${_pct:-0} * 10 ))
      ;;
  esac

  _show=0
  if [ "$_first" -eq 1 ] || [ "$_pct_int" -ge 75 ]; then
    _show=1
  else
    _elapsed=$((_window - _remaining))
    if [ "$_elapsed" -le 0 ]; then
      _show=1
    elif [ "$((_pct_x10 * _window))" -ge "$((1000 * _elapsed))" ]; then
      _show=1
    fi
  fi

  if [ "$_show" -eq 1 ]; then
    printf '%s\n%s\n' "$_pct_int" "$_remaining"
  fi
}

# Write a state file ($1) from a printf format and arguments, through a
# mktemp file and a rename: a concurrent run never reads it half-written, and
# a link planted at the path is replaced, not followed. A directory there is
# left alone, since mv would move the file into it.
write_state() {
  _state=$1; shift
  [ -d "$_state" ] && return 0
  # In a global, so the exit trap removes it if Claude Code cancels the run
  state_tmp=$(mktemp "$_state.XXXXXX" 2>/dev/null) || return 0
  # shellcheck disable=SC2059 # the format is the caller's
  printf "$@" > "$state_tmp" && mv -f "$state_tmp" "$_state" || rm -f "$state_tmp"
  state_tmp=""
}

# Strip leading zeros from the named variable's value, in place, so $(( ))
# doesn't read it as octal (050 would be 40, and 08 an error).
strip_zeros() {
  eval "_v=\${$1}"
  while :; do
    case "$_v" in 0[0-9]*) _v=${_v#0} ;; *) break ;; esac
  done
  eval "$1=\$_v"
}

input=$(cat)

# jq's printable, prefixed to each jq program that reads a name: control,
# zero-width, and bidi characters are dropped so a name can't move the
# cursor, recolor the line, or reverse what follows (the zero-width joiner
# stays, since emoji sequences need it), and a name with nothing visible left
# gives no output. src/input.rs drops the same set.
jq_printable='def printable: gsub("[[:cntrl:]\u00ad\u061c\u180e\u200b\u200c\u200e\u200f\u2028-\u202e\u2060-\u2064\u2066-\u2069\ufeff]"; "") | select(test("\\S"));'

# Single jq call to extract all fields. Each path is read through get, so a
# parent of the wrong type reads as null, and each value is coerced to a
# string or a whole number before @sh, so a field of the wrong type falls
# back to its default instead of failing the whole extraction (or, for an
# array, quoting as several words that eval would run as a command). printf,
# not echo: sh's echo interprets backslash escapes inside the JSON.
eval "$(printf '%s' "$input" | jq -r --arg home "${HOME:-}" "$jq_printable"'
  ($home | sub("/+$"; "")) as $home |
  def get(f): try f catch null;
  def str: if type == "string" or type == "number" then tostring else "" end;
  def int: if type == "number" then floor else 0 end;
  "cwd=\(get(.cwd) | str | @sh)",
  "dir_name=\((get(.workspace.project_dir) | str) as $p | if $p != "" then $p else get(.cwd) | str end | if $home != "" and sub("/+$"; "") == $home then "~" else split("/") | map(select(. != "")) | last // "" end | (printable // "") | @sh)",
  "start_dir=\((get(.workspace.project_dir) | str) as $p | if $p != "" then $p else get(.cwd) | str end | @sh)",
  "session_id=\(get(.session_id) | str | @sh)",
  "transcript_path=\(get(.transcript_path) | str | @sh)",
  "used=\(get(.context_window.used_percentage) | int | @sh)",
  "used_tokens=\(get(.context_window.total_input_tokens) | int | @sh)",
  "model=\(get(.model.display_name) | if type == "string" then sub(" *\\(.*\\)"; "") else "unknown" end | @sh)",
  "effort=\(get(.effort.level) | if type == "string" and test("\\A[a-z]+\\z") then (.[:1] | ascii_upcase) + .[1:] else "" end | @sh)",
  "fast=\(if get(.fast_mode) == true then "Fast" else "" end | @sh)",
  "duration_ms=\(get(.cost.total_duration_ms) | int | @sh)",
  "cost_cents=\(get(.cost.total_cost_usd) | if type == "number" and . > 0 and . < 1e9 then . * 100 + 0.5 | floor else 0 end | @sh)",
  "rl_5h_pct=\(get(.rate_limits.five_hour.used_percentage) | str | @sh)",
  "rl_5h_reset=\(get(.rate_limits.five_hour.resets_at) | str | @sh)",
  "rl_7d_pct=\(get(.rate_limits.seven_day.used_percentage) | str | @sh)",
  "rl_7d_reset=\(get(.rate_limits.seven_day.resets_at) | str | @sh)",
  "cache_warm=\(get(.prompt_cache.warm) | if . == true or . == "true" then "true" else "" end | @sh)",
  "cache_expires=\(get(.prompt_cache.expires_at) | int | @sh)"
' 2>/dev/null)"

# Defaults if jq fails or fields are missing
cwd=${cwd:-}; session_id=${session_id:-}; transcript_path=${transcript_path:-}
dir_name=${dir_name:-}; start_dir=${start_dir:-}
used=${used:-0}; used_tokens=${used_tokens:-0}; model=${model:-unknown}
effort=${effort:-}; fast=${fast:-}
duration_ms=${duration_ms:-0}; cost_cents=${cost_cents:-0}
rl_5h_pct=${rl_5h_pct:-}; rl_5h_reset=${rl_5h_reset:-}
rl_7d_pct=${rl_7d_pct:-}; rl_7d_reset=${rl_7d_reset:-}
cache_warm=${cache_warm:-}; cache_expires=${cache_expires:-}

# Validate numeric fields
case "$rl_5h_reset" in ""|*[!0-9]*) rl_5h_reset="" ;; esac
case "$rl_7d_reset" in ""|*[!0-9]*) rl_7d_reset="" ;; esac
case "$rl_5h_pct" in ""|*[!0-9.]*|*.*.*) rl_5h_pct="" ;; esac
case "$rl_7d_pct" in ""|*[!0-9.]*|*.*.*) rl_7d_pct="" ;; esac
# expires_at is null (jq → 0) when the last response reported no cache tokens
case "$cache_expires" in ""|0|*[!0-9]*) cache_expires="" ;; esac
case "$cost_cents" in ""|*[!0-9]*) cost_cents=0 ;; esac
for _var in rl_5h_reset rl_7d_reset rl_5h_pct rl_7d_pct; do strip_zeros "$_var"; done

# Validate model name: must match "Name N" or "Name N.N" (e.g. "Fable 5", "Opus 4.6", "Haiku 4.5")
# Garbled names from Claude Code (e.g. "Op.6") are treated as unknown so they don't pollute the cache
case "$model" in
  unknown) ;;
  *"
"*) model="unknown" ;; # grep would pass it on any one matching line
  *) printf '%s\n' "$model" | grep -qE '^[A-Z][a-z]+ [0-9]+(\.[0-9]+)?$' || model="unknown" ;;
esac

# Session-scoped state key (used by model cache and sliding window TPM)
safe_id=$(printf '%s' "$session_id" | tr -dc 'a-zA-Z0-9_-')

# Indicators to hide, from CLAUDE_STATUSLINE_HIDE: a comma-separated list of
# names (branch, diff, model, context, tpm, limits, cache). Spaces are
# tolerated and unknown names are ignored. A hidden indicator also skips the
# work behind it. Opt-in indicators (session, host, dir, effort, cost) are listed the
# same way in CLAUDE_STATUSLINE_SHOW.
hide_list=",$(printf '%s' "${CLAUDE_STATUSLINE_HIDE:-}" | tr -d ' '),"
show_list=",$(printf '%s' "${CLAUDE_STATUSLINE_SHOW:-}" | tr -d ' '),"
hidden() {
  case "$hide_list" in *,"$1",*) return 0 ;; esac
  return 1
}
shown() {
  case "$show_list" in *,"$1",*) return 0 ;; esac
  return 1
}

# Middle-truncate $1 past 19 characters, keeping 9 per side so a full ticket
# id (PRO-14555) survives the cut; 19 or fewer pass through untouched. The
# binary counts terminal columns and cuts between graphemes instead (#55). sed's
# `.` is a byte in the C locale (what we get when Claude Code starts without
# LANG), which would split a multibyte character. So pin the C locale and
# spell out a UTF-8 character ourselves: one non-continuation byte followed
# by its continuation bytes (octal 200-277).
middle_truncate() {
  # Fewer than 20 bytes is fewer than 20 characters: nothing to cut
  [ "${#1}" -lt 20 ] && { printf '%s' "$1"; return; }
  utf8_char=$(printf '[^\200-\277][\200-\277]*')
  printf '%s' "$1" | LC_ALL=C sed -E "s/^((${utf8_char}){9})(${utf8_char}){2,}((${utf8_char}){9})\$/\\1…\\4/"
}

# $1 made safe to print, with jq's printable above
printable() {
  printf '%s' "$1" | jq -Rrs "$jq_printable printable" 2>/dev/null
}

# PRETTY_HOSTNAME from a shell-style KEY=value file on stdin, as the binary
# reads it: the last assignment wins (indented or not), single quotes are
# literal, and elsewhere a backslash keeps the next character
pretty_hostname() {
  _value=$(sed -n '/^[[:space:]]*PRETTY_HOSTNAME=/{s///;h;};${g;p;}')
  case $_value in
    \'*\') _value=${_value#\'}; printf '%s' "${_value%\'}"; return ;;
    \"*\") _value=${_value#\"}; _value=${_value%\"} ;;
    \'* | \"*) return ;;
  esac
  printf '%s' "$_value" | LC_ALL=C sed 's/\\\(.\)/\1/g'
}

# Temp file cleanup (set once, covers all temp files created below)
untracked_list=""
state_tmp=""
trap 'rm -f "$untracked_list" "$state_tmp"' EXIT
# Claude Code cancels a run that's still going when the next update arrives;
# exiting from the signal runs the cleanup above, which an unhandled signal
# would skip
trap 'exit 143' HUP INT TERM

# Tokens per minute: a sliding window over the session transcript.
#
# The bolt measures work, not cost. Every assistant line in the transcript
# carries a timestamp and the API's usage block, and the sum of fresh input,
# cache writes, and cache reads is the size of the context that call saw.
# A message's work is how much that context grew over the previous message
# in the same file (the new tool results and user text) plus its output.
# The previous output is part of that growth, since it joins the context for
# the next call, so it is subtracted rather than counted twice. Re-reading
# existing context, or rewriting it to cache after the cache went cold,
# moves tokens between usage columns without growing the context, so it
# doesn't register; line 2 already shows the cache going cold. A shrink
# (compaction) counts as zero, and the first message in a file has nothing
# to diff against, so only its output counts. Claude Code also writes
# synthetic assistant entries after API errors, with an id and timestamp but
# no usage; anything with no input context is dropped so it can't become a
# zero baseline that makes the next real response look like all new work.
# Streaming repeats a message id
# once per content block with a growing output count, so each id is taken
# at its largest output. Subagent transcripts are summed the same way.
#
# The window is capped at the session's own lifetime (total_duration_ms,
# which restarts from zero on resume even though cost carries over), so a
# resumed session doesn't inherit pre-resume messages and a fresh one gets
# a real rate from its first response, with a one-minute floor so that
# first response isn't divided by a handful of seconds. The floor widens the
# divisor only, never the lookback, so a session resumed seconds ago still
# sees nothing from the previous process. Only files modified inside the
# window are parsed, and only their tails; assistant lines are a few percent
# of a transcript's bytes, so grep narrows the input before jq parses it. A
# busy five minutes can write several MB, hence the 16MB tail.
#
# The cutoff is a UTC ISO-8601 string compared lexically against the
# transcript's timestamps (always UTC with a Z suffix). jq 1.6, still what
# apt ships, parses ISO dates in local time, so no date parsing happens in jq.
tpm=0
if ! hidden tpm && [ -n "$transcript_path" ] && [ "$duration_ms" -gt 0 ] 2>/dev/null; then
  lookback_ms=$TPM_WINDOW_MS
  [ "$duration_ms" -lt "$lookback_ms" ] && lookback_ms=$duration_ms
  window_ms=$lookback_ms
  [ "$window_ms" -lt "$TPM_WINDOW_MIN_MS" ] && window_ms=$TPM_WINDOW_MIN_MS
  # BSD find documents rounding file age up to whole minutes, so look one
  # minute past the window; the timestamp cutoff below enforces the edge.
  window_files=$(find "$transcript_path" "${transcript_path%.jsonl}/subagents" \
    -maxdepth 1 -name '*.jsonl' -mmin "-$((TPM_WINDOW_MS / 60000 + 1))" 2>/dev/null)
  cutoff_s=$(( $(date +%s) - lookback_ms / 1000 ))
  # BSD date takes -r <epoch>, GNU date takes -d @<epoch>. The .000Z suffix
  # keeps a fractional timestamp in the cutoff second from sorting below it.
  cutoff=$(date -u -r "$cutoff_s" +%Y-%m-%dT%H:%M:%S.000Z 2>/dev/null \
    || date -u -d "@$cutoff_s" +%Y-%m-%dT%H:%M:%S.000Z 2>/dev/null)
  # An empty cutoff would admit the whole tail, so require one
  if [ -n "$window_files" ] && [ -n "$cutoff" ]; then
    window_tokens=$(printf '%s\n' "$window_files" | while IFS= read -r f; do
        # dd with a 1MB block skip, not tail -c: BSD tail walks the whole
        # file for a byte count, which costs ~0.3s on a 13MB transcript.
        size=$(wc -c < "$f")
        if [ "$size" -gt "$TPM_TAIL_BYTES" ] 2>/dev/null; then
          dd if="$f" bs=1048576 skip=$(( (size - TPM_TAIL_BYTES) / 1048576 )) 2>/dev/null
        else
          cat "$f"
        fi | grep -a -F '"type":"assistant"' | jq -nR --arg cutoff "$cutoff" '
          def n: if type == "number" then floor else 0 end;
          [ inputs | fromjson? | objects | select(.type == "assistant")
            | select((.message | type) == "object") | .message as $m
            | select($m.id != null and (.timestamp | type) == "string"
                     and (.timestamp | test("^[0-9]{4}-[0-9]{2}-[0-9]{2}T.*Z$")))
            | ($m.usage | if type == "object" then . else {} end) as $u
            | { id: $m.id, ts: .timestamp,
                ctx: (($u.input_tokens | n) + ($u.cache_creation_input_tokens | n)
                      + ($u.cache_read_input_tokens | n)),
                out: ($u.output_tokens | n) }
            | select(.ctx > 0) ]
          | group_by(.id) | map(max_by(.out)) | sort_by(.ts)
          | [ range(length) as $i | .[$i] + { prev: (if $i > 0 then .[$i - 1] else null end) } ]
          | map(select(.ts >= $cutoff)
                | .out + (if .prev == null then 0
                          else ([.ctx - .prev.ctx - .prev.out, 0] | max) end))
          | add // 0
        ' 2>/dev/null
      done | awk '{ s += $1 } END { print s + 0 }')
    case "$window_tokens" in ""|*[!0-9]*) window_tokens=0 ;; esac
    tpm=$(( window_tokens * 60000 / window_ms ))
  fi
fi

# Per-session model cache — prevents global model changes in other sessions
# from affecting this session's display before it has new activity.
#
# State file format (2 lines):
#   line 1: last known model string for this session
#   line 2: duration_ms at the time that model was recorded
# Before 1.16, line 2 was the context size and line 3 the duration.
#
# Update rule: only replace the cached model when duration_ms has increased,
# meaning this session processed a real assistant turn.
# A model change with no new turn will take effect on the next turn.
if [ -n "$safe_id" ]; then
  model_file="/tmp/${MODEL_STATE_PREFIX}-${safe_id}"
  if [ -f "$model_file" ]; then
    cached_model=$(sed -n '1p' "$model_file")
    cached_duration=$(sed -n '3p' "$model_file")
    [ -n "$cached_duration" ] || cached_duration=$(sed -n '2p' "$model_file")
    # Reject a non-numeric cached value (e.g. from a corrupted/truncated file)
    case "$cached_duration" in ""|*[!0-9]*) cached_duration=0 ;; esac
    strip_zeros cached_duration
    if [ "$duration_ms" -lt "$cached_duration" ] 2>/dev/null; then
      # duration_ms went backwards → session restarted; reset cache
      [ "$model" != "unknown" ] && write_state "$model_file" '%s\n%s\n' "$model" "$duration_ms"
    elif [ "$duration_ms" -gt "$cached_duration" ] 2>/dev/null && [ "$model" != "unknown" ]; then
      # New activity with a known model → update cache
      write_state "$model_file" '%s\n%s\n' "$model" "$duration_ms"
    else
      # No new activity, or model is unknown → keep cached model
      if [ -n "$cached_model" ]; then
        model="$cached_model"
      fi
    fi
  elif [ "$model" != "unknown" ]; then
    # First invocation for this session → initialize cache
    # Skip initialization if model is unknown (jq failure) to avoid caching a bad value
    write_state "$model_file" '%s\n%s\n' "$model" "$duration_ms"
  fi
fi

# The clamp keeps a malformed payload from widening line 1
[ "$used" -gt 100 ] 2>/dev/null && used=100
[ "$used" -lt 0 ] 2>/dev/null && used=0

autocompact_off() {
  for _flag in "${DISABLE_AUTO_COMPACT:-}" "${DISABLE_COMPACT:-}"; do
    case "$_flag" in 1|[Tt][Rr][Uu][Ee]|[Yy][Ee][Ss]|[Oo][Nn]) return 0 ;; esac
  done
  # Highest precedence first; the first file with the key decides
  for _file in "${start_dir:+$start_dir/.claude/settings.local.json}" \
    "${start_dir:+$start_dir/.claude/settings.json}" \
    "${CLAUDE_CONFIG_DIR:-${HOME:+$HOME/.claude}}/settings.json"; do
    grep -qs autoCompactEnabled "$_file" || continue
    case "$(jq -r '.autoCompactEnabled | booleans' "$_file" 2>/dev/null)" in
      true) return 1 ;;
      false) return 0 ;;
    esac
  done
  return 1
}

# Scale `used` so 100% is where Claude Code autocompacts. It measures
# used_percentage against the autocompact window, but compacts 33k tokens
# before that window fills (a 400k window compacts at 367k, 1M at 967k;
# observed, not documented). The payload doesn't carry the window's size, so
# it's worked out from the token count. Shown as sent when the count is missing
# or implies a window under Claude Code's 100k minimum (90k, as the percentage
# is rounded), or under 10%, where a whole-number percentage is too coarse to
# work the window out from. Also as sent with autocompact off: nothing compacts
# and Claude Code measures against the full context window.
case "$used_tokens" in ""|*[!0-9]*|?????????????*) used_tokens=0 ;; esac
if ! hidden context && [ "$used_tokens" -gt 0 ] && [ "$used" -ge 10 ] 2>/dev/null; then
  ctx_window=$((used_tokens * 100 / used))
  # The percentage is rounded, so this drifts as tokens grow and the result
  # could go down; a round size within the rounding is taken as the real one
  for _step in 500000 100000 50000 10000; do
    _round=$(((ctx_window + _step / 2) / _step * _step))
    _off=$((_round * used - used_tokens * 100))
    if [ "${_off#-}" -le "$_round" ]; then ctx_window=$_round; break; fi
  done
  if [ "$ctx_window" -ge 90000 ]; then
    scaled=$((used_tokens * 100 / (ctx_window - 33000)))
    [ "$scaled" -gt 100 ] && scaled=100
    if [ "$scaled" -ne "$used" ] && ! autocompact_off; then used=$scaled; fi
  fi
fi

# 5-char progress bar with 4 shades (░▒▓█), 20 visual steps
bar=""
for i in 0 1 2 3 4; do
  slot_start=$((i * 20))
  remainder=$((used - slot_start))
  if [ "$remainder" -ge 20 ]; then
    bar="${bar}█"
  elif [ "$remainder" -ge 13 ]; then
    bar="${bar}▓"
  elif [ "$remainder" -ge 7 ]; then
    bar="${bar}▒"
  else
    bar="${bar}░"
  fi
done

# Context color gradient (100% is where Claude Code compacts)
if [ "$used" -ge 90 ]; then
  ctx_color=$red # red: compaction imminent or past
elif [ "$used" -ge 75 ]; then
  ctx_color=$orange # orange
elif [ "$used" -ge 50 ]; then
  ctx_color=$yellow # yellow
elif [ "$used" -ge 35 ]; then
  ctx_color=$yellow_green # yellow-green
else
  ctx_color=$dim # dim
fi

sep="  "

# Git branch + uncommitted diff stats (tracked + untracked).
# Skipped entirely when both are hidden; the diff scan alone when only diff is.
branch=""
diff_stat=""
worktree_name=""          # worktree folder name, only when it differs from the branch
worktree_project=""       # in a worktree, the main checkout's path, for dir
worktree_root=""          # in a worktree, its root
worktree_display=""       # worktree name as rendered beside the branch (may be truncated)
branch_display=""         # branch as rendered beside the worktree name (may be truncated)
ahead_behind=""           # commits not pushed (↑N) and not pulled (↓N)
branch_glyph=$main_glyph  # main checkout
branch_color=$cyan # cyan
if [ -n "$cwd" ] && { ! hidden branch || ! hidden diff; }; then
  branch=$(git --no-optional-locks -C "$cwd" rev-parse --abbrev-ref HEAD 2>/dev/null)
  # Detached HEAD: show short SHA instead of literal "HEAD"
  [ "$branch" = "HEAD" ] && branch=$(git --no-optional-locks -C "$cwd" rev-parse --short HEAD 2>/dev/null)
  # Empty repo (no commits): fall back to symbolic ref for branch name
  [ -z "$branch" ] && branch=$(git --no-optional-locks -C "$cwd" symbolic-ref --short HEAD 2>/dev/null)
  if [ -n "$branch" ]; then
    # Worktree indicator: in a linked worktree the per-worktree git dir
    # (.git/worktrees/<name>) differs from the shared --git-common-dir (.git);
    # in the main checkout they're identical. Covers nested, sibling, and
    # detached-HEAD worktrees regardless of whether cwd is the top or a subdir.
    # --path-format=absolute forces --git-dir and --git-common-dir to the same
    # (absolute) form; without it, from a subdir of the main checkout git prints
    # git-dir absolute but common-dir relative, so the string compare below would
    # false-positive a plain main checkout as a worktree.
    if ! hidden branch; then
      gitpaths=$(git --no-optional-locks -C "$cwd" rev-parse --path-format=absolute --git-dir --git-common-dir --show-toplevel 2>/dev/null)
      gd=$(printf '%s\n' "$gitpaths" | sed -n '1p')
      gcd=$(printf '%s\n' "$gitpaths" | sed -n '2p')
      # Git before 2.31 doesn't know --path-format and echoes it back
      case "$gd" in --*) gd="" ;; esac
      if [ -n "$gd" ] && [ "$gd" != "$gcd" ]; then
        branch_glyph=$worktree_glyph    # worktree = a parallel copy of the repo
        branch_color=$mauve # light mauve, distinct from the cyan main checkout
        # Worktree name = folder name of the worktree root (third rev-parse
        # output, --show-toplevel). Not the git-dir basename: that goes stale
        # after `git worktree move` and gains numeric suffixes on basename
        # collisions. Suppressed when it matches the branch (the common case)
        # so we don't render "feature feature".
        worktree_root=$(printf '%s\n' "$gitpaths" | sed -n '3p')
        worktree_name=${worktree_root##*/}
        # Three folder spellings carry no information the branch doesn't, so
        # they collapse too:
        #   - the branch with slashes flattened to dashes (fix/tpm -> fix-tpm)
        #   - Claude Code's own layout, .claude/worktrees/<name> on branch
        #     worktree-<name> (it already turns slashes into "+" on both sides)
        #   - a sibling folder prefixed with the repo name (myrepo-fix-tpm),
        #     the repo being the main checkout that owns --git-common-dir
        # A collision suffix (fix-tpm-2) deliberately does not: it's the one
        # thing that tells two worktrees on the same branch apart.
        norm_branch=$(printf '%s' "$branch" | tr '/' '-')
        # The main checkout's path: /work/app for /work/app/.git, for a bare
        # /work/app.git, and for a bare repo in a hidden folder beside its
        # worktrees (/work/app/.bare). Only a bare repo loses .git, so a
        # checkout in app.git/ keeps its name.
        case $gcd in
          */.git) worktree_project=${gcd%/.git} ;;
          *) case ${gcd##*/} in
               .*) worktree_project=${gcd%/*} ;;
               *) worktree_project=${gcd%.git} ;;
             esac ;;
        esac
        repo_name=${worktree_project##*/}
        case "$worktree_name" in
          "$norm_branch" | "${branch#worktree-}" | "${repo_name}-${norm_branch}")
            worktree_name="" ;;
        esac
        # Different names render as a pair; middle-truncate both so the pair
        # can't blow out the line. The tail is kept, so a collision suffix
        # survives the cut.
        if [ -n "$worktree_name" ]; then
          worktree_display=$(middle_truncate "$worktree_name")
          branch_display=$(middle_truncate "$branch")
        fi
      fi
      # Counted against the upstream as of the last fetch; no upstream, no count
      if counts=$(git --no-optional-locks -C "$cwd" rev-list --left-right --count 'HEAD...@{upstream}' 2>/dev/null); then
        read -r ahead behind <<EOF
$counts
EOF
        [ "$ahead" -gt 0 ] 2>/dev/null && ahead_behind="↑$ahead"
        [ "$behind" -gt 0 ] 2>/dev/null && ahead_behind="${ahead_behind:+$ahead_behind }↓$behind"
      fi
    fi
    if ! hidden diff; then
      added=0
      removed=0
      # Tracked changes require at least one commit
      if git --no-optional-locks -C "$cwd" rev-parse --verify --quiet HEAD 2>/dev/null >/dev/null; then
        # Tracked changes (text)
        stat=$(git --no-optional-locks -C "$cwd" diff --shortstat HEAD -- 2>/dev/null)
        added=$(printf '%s\n' "$stat" | grep -oE '[0-9]+ insertion' | grep -oE '[0-9]+')
        removed=$(printf '%s\n' "$stat" | grep -oE '[0-9]+ deletion' | grep -oE '[0-9]+')
        added=${added:-0}
        removed=${removed:-0}
        # Tracked binary changes: +1 per added/modified, -1 per deleted
        bin_added=$(git --no-optional-locks -C "$cwd" diff --diff-filter=AM --numstat HEAD -- 2>/dev/null | grep -c '^-' || true)
        bin_deleted=$(git --no-optional-locks -C "$cwd" diff --diff-filter=D --numstat HEAD -- 2>/dev/null | grep -c '^-' || true)
        added=$((added + bin_added))
        removed=$((removed + bin_deleted))
      fi
      # Untracked files: text lines + binary files counted as +1 each (cap at 10k)
      untracked_lines=0
      untracked_capped=0
      untracked_list=$(mktemp)
      git --no-optional-locks -C "$cwd" ls-files --others --exclude-standard -z 2>/dev/null > "$untracked_list"
      total_untracked=$(tr -cd '\0' < "$untracked_list" | wc -c | tr -d ' ')
      total_untracked=${total_untracked:-0}
      if [ "$total_untracked" -gt 0 ] 2>/dev/null; then
        # ls-files prints paths relative to $cwd, so grep has to run there
        # (CDPATH unset, so cd prints nothing into the count). -D skip: a
        # FIFO would block grep until a writer appears. -- so a file named
        # like an option (-r) is read as a file. LC_ALL=C so GNU grep doesn't
        # stop at a byte that isn't valid UTF-8; -I still means a NUL byte.
        # Text file lines
        raw_count=$(CDPATH= cd "$cwd" 2>/dev/null && LC_ALL=C xargs -0 grep -D skip -Ih -e '' -- < "$untracked_list" 2>/dev/null | head -n 10001 | wc -l | tr -d ' ')
        raw_count=${raw_count:-0}
        if [ "$raw_count" -gt 10000 ] 2>/dev/null; then
          untracked_capped=1
          untracked_lines=10000
        else
          untracked_lines=$raw_count
        fi
        # Binary files: count each as +1 (total minus text files)
        text_files=$(CDPATH= cd "$cwd" 2>/dev/null && LC_ALL=C xargs -0 grep -D skip -Il -e '' -- < "$untracked_list" 2>/dev/null | wc -l | tr -d ' ')
        text_files=${text_files:-0}
        binary_count=$((total_untracked - text_files))
        [ "$binary_count" -gt 0 ] 2>/dev/null && untracked_lines=$((untracked_lines + binary_count))
      fi
      rm -f "$untracked_list"
      [ "$untracked_lines" -gt 0 ] 2>/dev/null && added=$((added + untracked_lines))
      if [ "$added" -gt 0 ] || [ "$removed" -gt 0 ]; then
        diff_stat=""
        if [ "$untracked_capped" -eq 1 ]; then
          # Counting stopped at the cap, so the true count is at least this
          diff_stat="${diff_stat}${green}+$((added / 1000))k+${reset}"
        elif [ "$added" -gt 0 ]; then
          diff_stat="${diff_stat}${green}+${added}${reset}"
        fi
        if [ "$removed" -gt 0 ]; then
          [ "$added" -gt 0 ] && diff_stat="${diff_stat} "
          diff_stat="${diff_stat}${red}-${removed}${reset}"
        fi
      fi
    fi
  fi
fi

# Rate limit visibility (each window shown independently)
show_5h=0
show_7d=0
rl_5h_pct_int=0
rl_7d_pct_int=0
remaining_5h=0
remaining_7d=0

if ! hidden limits && { [ -n "$rl_5h_pct" ] || [ -n "$rl_7d_pct" ]; }; then
  _now=$(date +%s)

  # First invocation of this session (show for USAGE_FIRST_WINDOW_S seconds)?
  # State file creation is deferred until a window actually renders, so partial
  # data (e.g. pct without reset) does not burn the first-usage grace period.
  first_usage=0
  usage_state_exists=0
  if [ -n "$safe_id" ]; then
    usage_state="/tmp/${USAGE_STATE_PREFIX}-${safe_id}"
    if [ ! -f "$usage_state" ]; then
      first_usage=1
    else
      usage_state_exists=1
      usage_created=$(head -1 "$usage_state" 2>/dev/null)
      case "$usage_created" in *[!0-9]*|"") usage_created="" ;; esac
      if [ -n "$usage_created" ] && [ "$((_now - usage_created))" -lt "$USAGE_FIRST_WINDOW_S" ] 2>/dev/null; then
        first_usage=1
      fi
    fi
  else
    first_usage=1
  fi

  # 5h window (18000s total)
  if [ -n "$rl_5h_pct" ] && [ -n "$rl_5h_reset" ]; then
    result_5h=$(should_show_window "$rl_5h_pct" "$rl_5h_reset" 18000 "$first_usage")
    if [ -n "$result_5h" ]; then
      show_5h=1
      rl_5h_pct_int=$(echo "$result_5h" | sed -n '1p')
      remaining_5h=$(echo "$result_5h" | sed -n '2p')
    fi
  fi

  # 7d window (604800s total)
  if [ -n "$rl_7d_pct" ] && [ -n "$rl_7d_reset" ]; then
    result_7d=$(should_show_window "$rl_7d_pct" "$rl_7d_reset" 604800 "$first_usage")
    if [ -n "$result_7d" ]; then
      show_7d=1
      rl_7d_pct_int=$(echo "$result_7d" | sed -n '1p')
      remaining_7d=$(echo "$result_7d" | sed -n '2p')
    fi
  fi

  # Create state file only once a window has actually rendered
  if [ "$usage_state_exists" -eq 0 ] && [ -n "$safe_id" ] \
     && { [ "$show_5h" -eq 1 ] || [ "$show_7d" -eq 1 ]; }; then
    write_state "$usage_state" '%s\n' "$_now"
  fi
fi

# Prompt cache state. Warmth is computed from expires_at against the clock
# rather than trusting `warm`: Claude Code re-runs the script the moment a warm
# cache reaches expires_at, but the payload it hands over may still say warm.
# Hidden while comfortably warm (> CACHE_SHOW_S left) or when there is no data.
cache_seg=""
if ! hidden cache && [ -n "$cache_expires" ]; then
  _now=${_now:-$(date +%s)}
  cache_left=$((cache_expires - _now))
  if [ "$cache_warm" != "true" ] || [ "$cache_left" -le 0 ]; then
    cache_seg="${blue}cache cold"          # blue
  elif [ "$cache_left" -le "$CACHE_SHOW_S" ]; then
    if [ "$cache_left" -lt 300 ]; then
      cache_color=$red  # red: under 5m
    elif [ "$cache_left" -lt 600 ]; then
      cache_color=$orange  # orange: under 10m
    else
      cache_color=$yellow  # yellow: 10m to 15m
    fi
    if [ "$cache_left" -lt 60 ]; then
      cache_countdown="<1m"    # a refresh tick can't support second precision
    else
      cache_countdown=$(fmt_countdown "$cache_left")
    fi
    cache_seg="${cache_color}cache ${cache_countdown}"
  fi
fi

# This machine's name, to tell sessions on different machines apart: the one
# set in CLAUDE_STATUSLINE_HOST, else the name people know it by (macOS's
# computer name, Linux's pretty hostname), else the hostname up to its first
# dot. The binary reads the same names without running a program.
host_name=""
if shown host && ! hidden host; then
  host_os=""
  command -v scutil >/dev/null 2>&1 && host_os=Darwin
  [ -n "${CLAUDE_STATUSLINE_HOST:-}" ] && host_name=$(printable "$CLAUDE_STATUSLINE_HOST")
  if [ -z "$host_name" ]; then
    if [ "$host_os" = Darwin ]; then
      host_name=$(printable "$(scutil --get ComputerName 2>/dev/null </dev/null)")
    elif [ -r /etc/machine-info ]; then
      host_name=$(printable "$(pretty_hostname </etc/machine-info)")
    fi
  fi
  if [ -z "$host_name" ]; then
    host_name=$(uname -n 2>/dev/null)
    host_name=$(printable "${host_name%%.*}")
  fi
  host_name=$(middle_truncate "$host_name")
  # The OS's logo, as the binary picks it when it's built
  if [ -n "$nerd" ]; then
    [ -n "$host_os" ] || host_os=$(uname -s 2>/dev/null)
    case $host_os in
      Darwin) host_glyph='\363\260\200\265' ;;                   # md-apple
      Linux) host_glyph='\363\260\214\275' ;;                    # md-linux
      MINGW* | MSYS* | CYGWIN*) host_glyph='\363\260\226\263' ;; # md-microsoft_windows
      *) host_glyph='\363\260\215\271' ;;                        # md-monitor
    esac
  fi
fi

# Session name, e.g. "extension-69". Claude Code's statusline JSON only carries
# a name the user set or the AI generated, not the default one that peer
# messaging uses, so read it from the session registry. It can change on
# /rename, so look it up on every run. grep picks the files that mention the
# id; each is joined onto one line and parsed leniently, so a half-written
# record is skipped rather than hiding the name. A crashed pid's leftover
# record can share the id with a resumed one, so the newest numeric updatedAt
# wins, and on a tie the last file in byte order (as the binary does).
session_name=""
if shown session && ! hidden session && [ -n "$session_id" ] && [ -n "${CLAUDE_CONFIG_DIR:-$HOME}" ]; then
  session_name=$(grep -l -F -- "$session_id" "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/sessions/*.json 2>/dev/null |
    LC_ALL=C sort | while IFS= read -r f; do { tr -d '\n' < "$f"; } 2>/dev/null; echo; done |
    jq -Rrn --arg id "$session_id" "$jq_printable"'[inputs | fromjson? | objects | select(.sessionId == $id)] | max_by(.updatedAt | numbers // null) | .name | strings | printable' 2>/dev/null)
  session_name=$(middle_truncate "$session_name")
fi

# The project's folder name: where Claude Code started (extracted with the
# payload above), or when it started in a linked worktree the main checkout,
# since the branch already names the worktree. Git reports physical paths, so
# the start and home are resolved before comparing. Either drops the
# characters the session name does.
if shown dir && ! hidden dir; then
  if [ -n "$worktree_project" ] && [ -n "$worktree_root" ]; then
    start_phys=$(CDPATH= cd -- "$start_dir" 2>/dev/null && pwd -P) || start_phys=$start_dir
    case "$start_phys" in
      "$worktree_root" | "$worktree_root"/*)
        home_phys=$(CDPATH= cd -- "${HOME:-/nonexistent}" 2>/dev/null && pwd -P) || home_phys=""
        dir_name=$(jq -nr --arg p "$worktree_project" --arg home "$home_phys" "$jq_printable"'
          ($home | sub("/+$"; "")) as $home | $p
          | if $home != "" and sub("/+$"; "") == $home then "~" else split("/") | map(select(. != "")) | last // "" end
          | printable' 2>/dev/null)
        ;;
    esac
  fi
  if [ -n "$dir_name" ]; then
    dir_name=$(middle_truncate "$dir_name")
  fi
else
  dir_name=""
fi

# ─── Line 1: name, host, dir, branch, diff, model, context, tpm, cost ───

# emit FORMAT [ARG...]: print one segment, separated from the previous one
line1_empty=1
emit() {
  if [ "$line1_empty" -eq 1 ]; then line1_empty=0; else printf '%s' "$sep"; fi
  printf "$@"
}

if [ -n "$session_name" ]; then
  emit "${dim}@%s${reset}" "$session_name"
fi
if [ -n "$host_name" ]; then
  emit "${dim}${host_glyph} %s${reset}" "$host_name"
fi
if [ -n "$dir_name" ]; then
  emit "${dim}${folder_glyph}%s${folder_mark}${reset}" "$dir_name"
fi
if ! hidden branch && [ -n "$branch" ]; then
  if [ -n "$worktree_name" ]; then
    # Worktree name (always mauve here) leads; branch trails dimmed
    emit "${branch_color}${branch_glyph} %s${reset} ${dim}%s${reset}" "$worktree_display" "$branch_display"
  else
    emit "${branch_color}${branch_glyph} %s${reset}" "$branch"
  fi
  if [ -n "$ahead_behind" ]; then
    printf " ${dim}%s${reset}" "$ahead_behind"
  fi
fi
if [ -n "$diff_stat" ]; then
  emit '%b' "$diff_stat"
fi
# The model, its effort level, and fast mode, one space apart
model_empty=1
model_part() {
  if [ "$model_empty" -eq 1 ]; then model_empty=0; emit "$@"; else printf ' '; printf "$@"; fi
}
if ! hidden model; then
  model_part "${light}${model_glyph}%s${reset}" "$model"
fi
if [ -n "$effort" ] && shown effort && ! hidden effort; then
  model_part "${dim}%s${reset}" "$effort"
fi
if [ -n "$fast" ] && ! hidden fast; then
  model_part "${cyan}%s${reset}" "$fast"
fi
if ! hidden context; then
  emit "${ctx_color}%s %s%%${reset}" "$bar" "$used"
fi
if [ "$tpm" -gt 0 ]; then
  if [ "$tpm" -ge 100000000 ]; then
    tpm_display="$((tpm / 1000000))M"
  elif [ "$tpm" -ge 1000000 ]; then
    tpm_display="$((tpm / 1000000)).$((tpm % 1000000 / 100000))M"
  elif [ "$tpm" -ge 100000 ]; then
    tpm_display="$((tpm / 1000))k"
  elif [ "$tpm" -ge 1000 ]; then
    tpm_display="$((tpm / 1000)).$((tpm % 1000 / 100))k"
  else
    tpm_display="$tpm"
  fi
  if [ "$tpm" -ge 1000000 ]; then
    bolt_color=$pink    # hot pink: ludicrous, likely a measurement glitch
  elif [ "$tpm" -ge 20000 ]; then
    bolt_color=$violet
  elif [ "$tpm" -ge 10000 ]; then
    bolt_color=$red
  elif [ "$tpm" -ge 5000 ]; then
    bolt_color=$orange
  elif [ "$tpm" -ge 1000 ]; then
    bolt_color=$yellow
  else
    bolt_color=""
  fi
  # Back to dim after a colored bolt
  emit "${dim}${bolt_color}${tpm_glyph}${bolt_color:+$dim} %s tpm${reset}" "$tpm_display"
fi
# Session cost: dollars and cents under $1000, then rounded to the nearest dollar
if shown cost && ! hidden cost && [ "$cost_cents" -gt 0 ]; then
  if [ "$cost_cents" -ge 100000 ]; then
    emit "${dim}\$%d${reset}" "$(((cost_cents + 50) / 100))"
  else
    emit "${dim}\$%d.%02d${reset}" "$((cost_cents / 100))" "$((cost_cents % 100))"
  fi
fi

# ─── Line 2: rate limit usage, prompt cache ───

if [ "$show_5h" -eq 1 ] || [ "$show_7d" -eq 1 ] || [ -n "$cache_seg" ]; then
  [ "$line1_empty" -eq 0 ] && printf '\n'

  if [ "$show_5h" -eq 1 ]; then
    rl_5h_color=$(usage_color "$rl_5h_pct_int")
    rl_5h_vcolor=$(usage_value_color "$rl_5h_pct_int")
    countdown_5h=$(fmt_countdown "$remaining_5h")
    printf "${rl_5h_color}5h ${rl_5h_vcolor}%s%%${reset} ${countdown}%s${reset}" "$rl_5h_pct_int" "$countdown_5h"
  fi

  if [ "$show_7d" -eq 1 ]; then
    [ "$show_5h" -eq 1 ] && printf "$sep"
    rl_7d_color=$(usage_color "$rl_7d_pct_int")
    rl_7d_vcolor=$(usage_value_color "$rl_7d_pct_int")
    countdown_7d=$(fmt_countdown "$remaining_7d")
    printf "${rl_7d_color}7d ${rl_7d_vcolor}%s%%${reset} ${countdown}%s${reset}" "$rl_7d_pct_int" "$countdown_7d"
  fi

  if [ -n "$cache_seg" ]; then
    { [ "$show_5h" -eq 1 ] || [ "$show_7d" -eq 1 ]; } && printf "$sep"
    printf "%b${reset}" "$cache_seg"
  fi
fi

