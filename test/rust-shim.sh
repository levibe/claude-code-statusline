#!/bin/sh
# Stands in for statusline.sh when STATUSLINE_BIN is set, so the suite's
# `sh "$SCRIPT"` calls drive the Rust binary instead. Update checks stay off,
# and the note a freshly built binary shows is hidden, since the script has
# no such note; test/update.bats covers it.
# Cleaned as statusline.sh reads it (spaces, then trailing newlines) before
# appending, so a value ending in a newline still matches
hide=$(printf '%s' "${CLAUDE_STATUSLINE_HIDE:-}" | tr -d ' ')
CLAUDE_STATUSLINE_HIDE="${hide:+$hide,}update" \
  CLAUDE_STATUSLINE_NO_UPDATE=1 exec "$STATUSLINE_BIN" "$@"
