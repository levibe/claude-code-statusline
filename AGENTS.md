## Shell script and Rust binary

The statusline ships as `statusline.sh` (POSIX sh + jq) and as a Rust binary built from `src/`. Given the same input and settings, both print the same statusline. A change to what it shows goes into both, with bats tests in `test/`, which run against each:

```sh
bats test/
cargo build --release && STATUSLINE_BIN=target/release/claude-code-statusline bats test/
```

Four differences are deliberate: only the binary shows the update note and the pull request, serves Codex's status line (`--codex`, tested in `test/codex.bats`), and truncates wide names by display width (#55). Where a test expects different output from each, branch on `STATUSLINE_BIN`.

Before pushing, run what `.github/workflows/ci.yml` runs.

## Codex and installation

- Keep host input in `src/claude.rs` and `src/codex.rs`. Share the layout in `src/render.rs`. Check equivalent rows in `test/codex.bats`.
- Keep the default install for Claude Code. Only register a Codex provider when Codex confirms it's missing. Preserve existing settings, including disabled providers.
- Test installer changes in `test/install.bats` with an isolated home. Check lookup errors, rollback after failed registration and a normal retry.
- Before release, try the shared binary in both apps. Check Codex discovery, selection in `/statusline` and the footer after restart.

## Copy

Terse and plain: the fewest everyday words that say what the user sees or does. How it works belongs in code comments.

- README "What it shows" rows: a short phrase ("Current git branch", "5-hour and 7-day usage, with time to reset"). Mechanics go in How it works, caveats in Configuration.
- Changelog: one line per change under `## Unreleased`, starting with a verb and naming the visible change ("Show the update note for 15 minutes instead of 10").
- Shipped copy (README, changelog, UI text) uses commas, colons, or parentheses where an em dash might go.

## Glyphs

Single-width text symbols, never emoji. A new glyph differs from those already in `src/render.rs` and from Claude Code's own `✻` and `⏺`.
