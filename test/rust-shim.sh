#!/bin/sh
# Stands in for statusline.sh when STATUSLINE_BIN is set, so the suite's
# `sh "$SCRIPT"` calls drive the Rust binary instead. Update checks stay off.
CLAUDE_STATUSLINE_NO_UPDATE=1 exec "$STATUSLINE_BIN" "$@"
