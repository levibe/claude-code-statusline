#!/bin/sh
# Stands in for statusline.sh when STATUSLINE_BIN is set, so the suite's
# `sh "$SCRIPT"` calls drive the Rust binary instead. Update checks stay off,
# and the note a freshly built binary shows is hidden, since the script has
# no such note; test/update.bats covers it.
CLAUDE_STATUSLINE_HIDE="${CLAUDE_STATUSLINE_HIDE:+$CLAUDE_STATUSLINE_HIDE,}update" \
  CLAUDE_STATUSLINE_NO_UPDATE=1 exec "$STATUSLINE_BIN" "$@"
