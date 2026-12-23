## Shell script and Rust binary

The statusline ships as `statusline.sh` (POSIX sh + jq) and as a Rust binary built from `src/`. Given the same input and settings, both print the same statusline. A change to what it shows goes into both, with bats tests in `test/`, which run against each:

```sh
bats test/
cargo build --release && STATUSLINE_BIN=target/release/claude-code-statusline bats test/
```

Six differences are deliberate: only the binary shows the update note and the pull request, stops waiting for a slow Git (tested in `test/git.bats`), serves Codex's status line (`--codex`, tested in `test/codex.bats`), reads Antigravity's payload (tested in `test/antigravity.bats`), and truncates wide names by display width (#55). Where a test expects different output from each, branch on `STATUSLINE_BIN`.

Before pushing, run what `.github/workflows/ci.yml` runs.

## Codex, Antigravity and installation

- Keep host input in `src/claude.rs`, `src/codex.rs` and `src/antigravity.rs`. Share the layout in `src/render.rs`. Check equivalent rows in `test/codex.bats`.
- One install for every app. The installer prints how to turn it on in each but never does it: adding the Codex server again drops the options set for it.
- Test installer changes in `test/install.bats`, which uses an isolated home.
- Before release, try the shared binary in every app. Check Codex discovery, selection in `/statusline` and the footer after restart.

## Copy

Terse and plain: the fewest everyday words that say what the user sees or does. How it works belongs in code comments.

- README "What it shows" rows: a short phrase ("Current git branch", "5-hour and 7-day usage, with time to reset"). Mechanics go in How it works, caveats in Configuration.
- Changelog: one line per change under `## Unreleased`, starting with a verb and naming the visible change ("Show the update note for 15 minutes instead of 10").
- Shipped copy (README, changelog, UI text) uses commas, colons, or parentheses where an em dash might go.

## Release images

A release that changes what the statusline shows gets an image in its GitHub release notes, not in `CHANGELOG.md`.

- Use the fewest images that show every visible change. Combine changes in one: the last version and this one on the same session, or one labeled row per app or state. Skip docs, fixes and spacing.
- Run each version's own binary or script (`git show v1.15.2:statusline.sh`) on the same made-up session, with an isolated home and cache. Never draw or edit the output by hand.
- Label each row in plain text. Don't draw one app's prompt around another app's statusline.
- Match what people see now: 24-bit color, and Nerd Font icons from 1.15.0 on.
- Before showing the images, check every changelog line against them: is the change there, are the numbers right, is an indicator missing?
- Save them as `screenshots/releases/<version>.png`, 640px wide at 2x. Link them by commit, so later changes don't alter old notes: `<img width="640" alt="..." src="https://github.com/levibe/statusline/raw/<commit>/screenshots/releases/<version>.png" />`. The alt text says what the image shows.
- Place them after the list of changes, above any Kudos line.

README screenshots come from `screenshots/generate.sh`. Retake them when a release changes colors, icons or indicators, and keep every indicator in `everything`.

## Glyphs

Single-width text symbols, never emoji. A new glyph differs from those already in `src/render.rs` and from Claude Code's own `✻` and `⏺`.
