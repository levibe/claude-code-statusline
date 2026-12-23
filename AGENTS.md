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

- Use the fewest images that show every visible change: the last version and this one on the same session, or one row per app or state. Skip docs, spacing and fixes that don't show.
- Run each version's own binary or script (`git show v1.15.2:statusline.sh`) on the same made-up session, with an isolated home and cache. Never draw or edit the output by hand.
- Use 24-bit color and Nerd Font icons. Label each row in plain text, with no app's prompt around it.
- Check the images against every changelog line before showing them: is each change there, are the numbers right, is an indicator missing?
- Commit them before the release as `screenshots/releases/<version>.png`, or `<version>-<what>.png` for more than one, 640px wide at 2x.
- Put them after the list of changes, above any Kudos line, with alt text that says what they show: `<img width="640" alt="..." src="https://github.com/levibe/statusline/raw/v<version>/screenshots/releases/<version>.png" />`

When colors, icons or indicators change, retake the README's screenshots too (`screenshots/generate.sh`). Its `everything` case shows every indicator.

## Glyphs

Single-width text symbols, never emoji. A new glyph differs from those already in `src/render.rs` and from Claude Code's own `✻` and `⏺`.
