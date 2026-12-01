#!/bin/sh
# Stands in for statusline.sh when STATUSLINE_BIN is set, so the suite's
# `sh "$SCRIPT"` calls drive the Rust binary instead: an old-dated copy, so
# it shows no update note (see test/helpers.bash), with update checks off
CLAUDE_STATUSLINE_NO_UPDATE=1 exec "${STATUSLINE_BIN_AGED:-$STATUSLINE_BIN}" "$@"
