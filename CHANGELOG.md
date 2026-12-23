# Changelog

## Unreleased

### Added

- Use the statusline in the Codex CLI too, with the same look and settings
- Use it in the Antigravity CLI too (binary only)
- Show reasoning effort after the model with `CLAUDE_STATUSLINE_SHOW=effort`
- Show `Fast` after the model while fast mode is on

### Changed

- Adjust the colors in terminals with 24-bit color: brighter reset times and violet bolt, less pink red, more vivid green, softer yellows
- Change `cache cold` to a brighter blue and merged pull requests to a bluer purple in terminals with 24-bit color

### Fixed

- Show 100% context where Claude Code autocompacts, not about 92%
- Wait at most 4 seconds for a slow Git (binary only)

### Removed

- Remove the `1M` marker after the model name

## 1.15.2

### Changed

- Change the Nerd Font icon for worktrees from a repository tile to stacked layers

## 1.15.1

### Fixed

- Leave a gap between the model icon and the model's name in Rex

## 1.15.0

### Added

- Show this machine's name (`⌂ studio`) after the session name, opt-in with `CLAUDE_STATUSLINE_SHOW=host`; `CLAUDE_STATUSLINE_HOST` sets a name of your own
- Show Nerd Font icons with `CLAUDE_STATUSLINE_ICONS=nerd`, including your OS's logo before the host; on by default in Rex

### Changed

- Mark the session name with `@`, as Claude Code does

## 1.14.3

### Fixed

- Show a capped line count as `+10k+` instead of `⚠ +10000`

## 1.14.2

### Fixed

- Keep a space between the worktree glyph and its name in Rex

## 1.14.1

### Fixed

- Keep colors vivid in terminals whose theme mutes the 256-color palette, such as Rex

## 1.14.0

### Added

- Show the branch's pull request and where it stands (`#57 checks running 3/5`) first on line 2, linked to the PR or the failing check (binary only, needs `gh`)

### Changed

- Describe the statusline as fast, clean and customizable in the README and crate metadata

## 1.13.0

### Added

- Show commits to push (`↑2`) and pull (`↓1`) after the branch

## 1.12.0

### Added

- Show the project folder name (`statusline/`) after the session name, opt-in with `CLAUDE_STATUSLINE_SHOW=dir`
- Show the session cost (`$1.24`) at the end of line 1, opt-in with `CLAUDE_STATUSLINE_SHOW=cost`

### Changed

- Show Claude Code's context percentage as sent instead of rescaling it; `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` no longer affects the statusline

## 1.11.0

### Added

- Show the session name (`⌂ extension-69`, or the `/rename` name) at the start of line 1, opt-in with `CLAUDE_STATUSLINE_SHOW=session`

### Fixed

- Truncate names by terminal width in the binary, keeping CJK text, emoji, and accented letters whole; `statusline.sh` still counts characters

## 1.10.1

### Changed

- Show the update note for 15 minutes instead of 10; it's a system notice, so `CLAUDE_STATUSLINE_HIDE` doesn't hide it

## 1.10.0

### Added

- Show `✔ statusline <version>` for 10 minutes after the binary updates or is installed

### Changed

- Show the prompt cache countdown from 15 minutes left, turning orange under 10 minutes and red under 5
- Use fixed 256-color codes for every color, so the statusline looks the same in any terminal theme; tuned for dark backgrounds

## 1.9.2

### Changed

- Describe the statusline as fast, beautiful, and minimal in the README and crate metadata, with the binary's speed against the script's
- Separate what running the statusline needs from what working on it needs in the README

## 1.9.1

### Added

- Print the `settings.json` entry to add after installing
- Attach `statusline.sh` and its `.sha256` to each release

### Changed

- Install the shell script from the latest release instead of `main`
- Start the binary's daily update check before rendering, so a release that fails to render can still update

### Fixed

- Round fractional token counts down and read a hide list ending in spaces and a newline in the binary, as `statusline.sh` does

## 1.9.0

### Added

- Add a native binary build (Rust) with the same output, configuration, and session state as `statusline.sh`
- Update the binary from GitHub releases at most once a day; `--update` updates now and `CLAUDE_STATUSLINE_NO_UPDATE=1` turns it off
- Add `install.sh` to download the binary for this platform

### Fixed

- Count untracked lines in `statusline.sh` when it runs outside the session's directory
- A mistyped payload field no longer blanks every other field in `statusline.sh`, and an array field can no longer run as a command
- Backslashes in the payload no longer reset `statusline.sh` under shells whose `echo` reads escapes (dash)
- Read `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` and rate limit values with leading zeros as decimal, not octal
- A malformed transcript line or fractional token count no longer zeroes throughput
- A model name spanning two lines shows as unknown instead of splitting the statusline
- A cancelled run no longer leaves temp files in `/tmp` under dash
- An untracked file named like an option (`-r`) is counted as a file, not passed to grep as a flag
- Untracked files with non-UTF-8 text are counted in full under GNU grep
- Git before 2.31 no longer marks every checkout as a worktree
- An untracked symlink to a FIFO no longer hangs the statusline
- Session state files are written atomically and no longer follow a link planted at their path

## 1.8.0

### Added

- Show the worktree's folder name in the branch segment when it differs from the branch (folder in mauve, branch dimmed alongside). Three spellings count as a match: the branch with slashes flattened (`fix-tpm` for `fix/tpm`), Claude Code's own `.claude/worktrees/<name>` on branch `worktree-<name>`, and a sibling folder prefixed with the repo name (`myrepo-fix-tpm`)
- Middle-truncate both names in that pair past 19 characters

## 1.7.0

### Added

- Show a prompt cache countdown on line 2: yellow from 10 minutes, orange under 5m, red under 2m, and `cache cold` in blue once it expires. Hidden while more than 10 minutes remain, and requires Claude Code 2.1.251 or later
- Add `CLAUDE_STATUSLINE_HIDE` to hide any indicators from a comma-separated list: `branch`, `diff`, `model`, `context`, `tpm`, `cache`, `limits`

### Fixed

- Compute TPM from the session transcript instead of the context-window snapshot. Fixes the inflated rate early in a session, the stuck non-zero rate on idle sessions, the stale rate after compaction, and the multi-million spike on resume
- Count only tokens added to the conversation plus output, so re-reading or rewriting context after the cache goes cold no longer counts as throughput

### Removed

- The sliding-window and subagent state files in `/tmp`, and the resume sentinel; the transcript is now the only source

## 1.6.0

### Added

- Mark a linked git worktree in the branch segment with a distinct icon and light-mauve color, distinguishing it from the main checkout at a glance

## 1.5.1

### Fixed

- Accept model names with a bare major version (e.g. "Fable 5"), which previously failed validation and displayed as "unknown"

## 1.5.0

### Added

- Format TPM values at or above 1M as `N.NM` with a hot-pink bolt color tier for high-throughput sessions
- Red color tier at 90%+ context usage to signal compaction is imminent (previous top tier was orange at 75%+)
- Respect `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` (1-100) when computing the effective context capacity

### Changed

- Context percentage now rescales so 100% matches the actual autocompact point instead of the raw window size. Displayed values will appear higher than before (e.g. 70% raw → 83% displayed on a 200k window) because Claude Code reserves ~33k tokens as an autocompact buffer. The old display suggested headroom that didn't exist

### Fixed

- Prevent spurious multi-million TPM readings after session resume by seeding the sliding window with a synthetic baseline and hiding the segment until a real post-resume rate is produced

## 1.4.0

### Added

- Show 1M context indicator after model name to disambiguate 200k and 1M context variants
- Use 4-shade progress bar (░▒▓█) for finer context usage granularity (20 visual steps instead of 5)

## 1.3.2

### Changed

- Display decimal precision for TPM values between 10k and 100k (e.g., "12.3k" instead of "12k")

## 1.3.1

### Fixed

- Hide branch indicator entirely in non-git directories instead of showing a lone icon

## 1.3.0

### Added

- Rate limit usage tracking for 5-hour and 7-day windows, shown on a second line
  - Smart visibility: shown on first session invocation, when on pace to hit the limit, or when usage exceeds 75%
  - Color-coded usage tiers (dim/yellow/orange/red) with rounded countdown to reset

### Fixed

- Fix bolt icon rendering as emoji on some terminals by using ϟ (koppa) text glyph

## 1.2.0

### Added

- Track subagent token usage in TPM calculation with mtime-based caching
- Add color tiers to TPM bolt indicator
- Add BATS test suite

### Fixed

- Fix wrong model name displaying when data from Claude Code is corrupted by adding model name format validation

## 1.1.0

### Added

- Sliding window TPM calculation using a 5-minute window for real-time throughput

### Fixed

- Fix model name bleeding across sessions

## 1.0.0

Initial release. Break out from dotfiles.

### Added

- Statusline showing branch, diff stats, model, context usage, and throughput
- Color-coded context bar with usage gradient
- POSIX shell compatibility
