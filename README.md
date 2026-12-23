# statusline

[![Release](https://img.shields.io/github/v/release/levibe/statusline)](https://github.com/levibe/statusline/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust binary](https://img.shields.io/badge/Binary-Rust-orange.svg)](src)
[![POSIX shell](https://img.shields.io/badge/Shell-POSIX-green.svg)](statusline.sh)
![macOS / Linux](https://img.shields.io/badge/macOS_|_Linux-compatible-lightgrey.svg)

A fast, clean and customizable statusline for [Claude Code](#claude-code), the [Codex CLI](#codex-cli) and the [Antigravity CLI](#antigravity-cli), written in Rust. It shows branch, diff, model, context, throughput, pull request, rate limits, and prompt cache, with optional session name, machine name, project folder, effort, and cost.

<img width="685" alt="Statusline under a Claude Code prompt: main branch, 121 lines added and 8 removed, Fable 5.2, context at 8%, 503 tokens per minute" src="screenshots/default.png" />

*Shown with [Nerd Font icons](#icons).*

## Design principles

- **Essential**: relevant indicators shown without extra labels, dividers, or empty states
- **Quiet**: supporting the main action, not competing with it
- **Fast**: the native binary redraws in milliseconds, even deep into a long session
- **Terminal-first**: plain text symbols, no emojis


## What it shows

| Indicator | Description | Thresholds |
|---|---|---|
| **Branch** | Current git branch, with commits to push (↑) and pull (↓) |  |
| **Diff** | Uncommitted additions and deletions |  |
| **Model** | Active model |  |
| **Context** | Context usage bar and percentage, where 100% is autocompact | Grey <35%, yellow-green 35%, yellow 50%, orange 75%, red 90% |
| **Throughput** | Tokens per minute | Grey <1k, yellow 1k, orange 5k, red 10k, violet 20k |
| **Pull request** | The branch's pull request and where it stands, linked | Shown while the branch has one. Yellow checks running or awaiting review, red failed, orange conflict or changes requested, green ready to merge, purple merged, grey draft or open |
| **Rate limits** | 5-hour and 7-day usage, with time to reset | Shown on first use, when on pace to hit the limit, and at 75% and above. Grey <50%, yellow 50%, orange 75%, red 90% |
| **Prompt cache** | Claude Code cache countdown, then `cache cold` | Shown in the last 15 minutes and once cold. Yellow from 15m, orange under 10m, red under 5m, blue when cold |

Indicators without data are hidden rather than shown empty, and any indicator can be turned off. See [Configuration](#configuration).

### Off by default

Turn these on with `CLAUDE_STATUSLINE_SHOW` (see [Configuration](#configuration)):

| Indicator | Description |
|---|---|
| **Session name** | Session or thread name, first on line 1 |
| **Host** | This machine's name, after the session name |
| **Project** | Project folder name, after the host |
| **Effort** | Reasoning effort, after the model |
| **Cost** | Session cost in US dollars, last on line 1 |

### Everything at once

<img width="930" alt="Two-line statusline with every indicator. Line 1: session search-fix, host studio, project app, branch 56-search with 2 commits to push and 1 to pull, 121 lines added and 8 removed, Opus 5.6 on high effort in fast mode, context at 91%, 24,000 tokens per minute, $4.87. Line 2: pull request 57 with 3 of 5 checks done, 5-hour usage at 88%, 7-day usage at 54%, 1 minute of prompt cache left" src="screenshots/everything.png" />

*Line 1: session name, host, project, branch with commits to push and pull, diff, model with effort and fast mode, context, throughput, and cost. Line 2: pull request, 5-hour and 7-day usage, and prompt cache.*


## Install

One binary works with all three apps on macOS and Linux (ARM64 or x86-64):

```bash
curl -fsSL https://raw.githubusercontent.com/levibe/statusline/main/install.sh | sh
```

It goes in `~/.claude/statusline`, and the installer prints how to turn it on in [Claude Code](#claude-code), and in [Codex](#codex-cli) and [Antigravity](#antigravity-cli) if you have them. To put it somewhere else, change the end of the command to `| CLAUDE_STATUSLINE_INSTALL=/path/to/file sh`.

## Claude Code

Add the `statusLine` entry printed by the installer to `~/.claude/settings.json`, inside the file's outer `{ }`, or create the file with exactly this if you don't have one. For a binary somewhere else, use the path the installer printed.

```json
{
  "statusLine": {
    "type": "command",
    "command": "~/.claude/statusline",
    "refreshInterval": 30
  }
}
```

Claude Code picks up the change on its own; restart it if the statusline doesn't appear. `refreshInterval` redraws the statusline every 30 seconds while you're idle, so the prompt cache countdown keeps ticking.

To check it works, run your command with a sample payload (swap in your command if it's not the default). This should print `✦ Fable 5.2  ░░░░░ 0%`:

```bash
echo '{"model":{"display_name":"Fable 5.2"}}' | ~/.claude/statusline
```


### Shell script (Claude Code only)

The POSIX script is for systems the binary doesn't support, or if you'd rather not run a binary. It needs `jq`, omits the pull request and update note, and is slower: with a 10 MB transcript, about 200 ms a redraw against 30 ms. To use it, download it and set the command above to `~/.claude/statusline.sh`.

```bash
curl -fsSL --create-dirs -o ~/.claude/statusline.sh https://github.com/levibe/statusline/releases/latest/download/statusline.sh && chmod +x ~/.claude/statusline.sh
```

## Codex CLI

Run this once, with your path if you installed it somewhere else:

```bash
codex mcp add claude-code-statusline -- ~/.claude/statusline --codex --auto-update
```

Then restart Codex and choose **claude-code-statusline** in `/statusline`. Before Codex 0.178, first enable **Custom status line** in `/experimental`.

Running the command again clears any options you set for it in Codex. To remove it, run `codex mcp remove claude-code-statusline`.

Set [the usual options](#configuration) in `~/.codex/config.toml`. Restart Codex after editing.

```toml
[mcp_servers.claude-code-statusline.env]
CLAUDE_STATUSLINE_SHOW = "session,effort"
```

Codex has no prompt cache countdown. Nerd Font icons are off by default, even in Rex: add `CLAUDE_STATUSLINE_ICONS = "nerd"` to turn them on.

## Antigravity CLI

Add this to `~/.gemini/antigravity-cli/settings.json`, inside the file's outer `{ }`, with your path if you installed it somewhere else:

```json
"statusLine": {
  "type": "command",
  "command": "~/.claude/statusline"
}
```

It replaces the built-in status line. To keep both, add `"stack_with_default": true`.

Set [the usual options](#configuration) in front of the command: `"CLAUDE_STATUSLINE_SHOW=session,effort ~/.claude/statusline"`.

Antigravity has no prompt cache countdown. It redraws only when something happens in the session, so pull request checks and reset times can be out of date while you're idle.


## Updates

Each [release](https://github.com/levibe/statusline/releases) has the binary for every platform and the matching `statusline.sh`; see the [changelog](CHANGELOG.md) for what changed.

The binary checks for updates in the background at most once a day, when Claude Code or Antigravity redraws, or the installed Codex provider starts. A failed download can retry after an hour. All copies on a machine share the check, so keep one copy for all your apps. The updater verifies the release checksum before replacing the binary.

Claude Code and Antigravity pick up the new version on their next redraw. Restart Codex to load it. For 15 minutes after installation or an update, a green `✔ statusline` shows the version. `CLAUDE_STATUSLINE_HIDE` doesn't hide it.

- To check now, run `~/.claude/statusline --update`.
- To turn off automatic checks, set `CLAUDE_STATUSLINE_NO_UPDATE=1` in each app that uses the binary. In Codex, add `CLAUDE_STATUSLINE_NO_UPDATE = "1"` to the server environment above.

The script doesn't update itself: run its download command again to get the latest release. To follow `main` instead, clone the repo and link the script into place, then `git pull` to update:

```bash
git clone https://github.com/levibe/statusline && ln -sf "$PWD/statusline/statusline.sh" ~/.claude/statusline.sh
```


## Configuration

Hide indicators you don't want by setting `CLAUDE_STATUSLINE_HIDE` to a comma-separated list of names. Put it in front of the command in `~/.claude/settings.json`:

```json
"command": "CLAUDE_STATUSLINE_HIDE=tpm ~/.claude/statusline"
```

Or add it to the `env` block in the same file, which the statusline inherits:

```json
"env": { "CLAUDE_STATUSLINE_HIDE": "tpm" }
```

| Name | Hides |
|---|---|
| `branch` | Branch name, worktree marker, and commits to push and pull |
| `diff` | Uncommitted additions and deletions |
| `model` | Model name |
| `fast` | Fast mode |
| `context` | Context usage bar and percentage |
| `tpm` | Throughput (tokens per minute) |
| `pr` | Pull request |
| `limits` | 5-hour and 7-day rate limits |
| `cache` | Prompt cache countdown and cold state |

Unknown names are ignored. A hidden indicator also skips the work behind it, so hiding `diff` avoids the git diff scan, hiding `tpm` avoids reading the session transcript, and hiding `pr` avoids calling `gh`.

Some indicators are off until you ask for them. Turn them on with `CLAUDE_STATUSLINE_SHOW`, a comma-separated list parsed the same way, set where you would set `CLAUDE_STATUSLINE_HIDE` (a name in both stays hidden):

| Name | Shows |
|---|---|
| `session` | Session or thread name, first on line 1. In Claude Code, read from its undocumented session files |
| `host` | This machine's name, after the session name: its computer name on macOS, its pretty hostname on Linux if set, else its hostname. Set `CLAUDE_STATUSLINE_HOST` to show a name of your own, such as `studio` |
| `dir` | Folder the app started in (`~/` at home). If it started in a worktree, the main checkout's folder, or the worktree's when `branch` is hidden. After the host |
| `effort` | Reasoning effort, after the model |
| `cost` | Session cost, last on line 1. In Claude Code, its estimate at API prices, not what a subscription bills. In Codex, only on some business and enterprise plans. In Antigravity, when it reports one |

### Icons

<img width="760" alt="Statusline with Nerd Font icons: an Apple logo before the host, a folder before the project, a branch, a four-pointed star before the model, and a lightning bolt before the throughput" src="screenshots/icons-on.png" />

Set `CLAUDE_STATUSLINE_ICONS=nerd`, the same way as `CLAUDE_STATUSLINE_HIDE`, to draw line 1 with Nerd Font icons, including your OS's logo before the host. Rex shows them by default; `CLAUDE_STATUSLINE_ICONS=plain` turns them off.

The icons need a Nerd Font, version 3.0 or later:

- **WezTerm, Ghostty and Rex** include one.
- **VS Code, Cursor and iTerm2:** install the icons alone (`brew install --cask font-symbols-only-nerd-font`, or `NerdFontsSymbolsOnly.zip` from the [Nerd Fonts releases](https://github.com/ryanoasis/nerd-fonts/releases/latest)) and add them after your usual font:
  - VS Code and Cursor: `"terminal.integrated.fontFamily": "Menlo, 'Symbols Nerd Font Mono'"` in settings
  - iTerm2: Settings › Profiles › Text › Use a different font for non-ASCII text, then pick Symbols Nerd Font Mono
- **Terminal.app** can't add a font, so switch to a complete Nerd Font, such as MesloLG Nerd Font Mono (`brew install --cask font-meslo-lg-nerd-font`).


## Requirements

To run it:

- `git`: branch and diff information
- [`jq`](https://jqlang.github.io/jq/): running the shell script
- Claude Code 2.1.251 or later for the prompt cache countdown, and 2.1.336 or later for context measured against autocompact
- Codex CLI 0.176 or later, if you use it with Codex
- Antigravity CLI 1.6.2 or later, if you use it with Antigravity (the version it's tested with)
- [`gh`](https://cli.github.com), signed in, for the pull request

`brew install git` or `apt install git`, plus `jq` for the script and `gh` (then `gh auth login`) for the pull request.

To work on it, you also need the tools in [Development](#development).


## How it works

- In Claude Code, 100% context is where it autocompacts, about 33k tokens before its autocompact window fills. With autocompact off in your user or project settings, it's the full context window. `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, which compacts earlier, isn't counted
- In Codex, 100% context is 90% of the model's window, where it compacts, or `model_auto_compact_token_limit` in `~/.codex/config.toml` if that's lower. Limits set anywhere else, such as a profile, aren't counted. If you moved that folder with `CODEX_HOME`, set it in the server's `env` too
- In Antigravity, 100% context is where it autocompacts, as it reports it. After compacting, the old percentage stays until the next response
- In Antigravity, rate limits are the ones the current model uses: Gemini models share one pair, Claude and GPT models another. Orchestrator can use both, so it shows none. First use lasts until your first message
- In Claude Code and Antigravity, Git gets 4 seconds a redraw, and what it hasn't finished by then is left out. The script has no limit
- Tracks text diffs, untracked files, and binary file changes (binary files count as +1 added or -1 removed)
- Counts untracked lines up to 10k, then shows the total as a floor (`+10k+`), so huge untracked files don't slow it down
- In Claude Code, throughput counts new conversation tokens and model output over the last 5 minutes, including subagents. Reading or caching existing context again adds nothing. Antigravity is measured the same way, without subagents
- In Codex, throughput counts uncached input and output over up to 5 minutes, starting with the first reading for each thread. A cache miss can count old context again
- In Codex, refreshes Git in the background every 5 seconds while Codex works, and every 30 while it waits for you. Git details appear after the first scan
- Shows short SHA on detached HEAD; falls back to symbolic ref in empty repos
- Counts commits to push and pull against the branch's upstream as of the last fetch; it never fetches, so `↓` updates when you or your editor do
- Marks a linked git worktree with a distinct icon and color, separating it from the main checkout. When the worktree's folder name differs from its branch, both are shown, each shortened in the middle past 19 columns (characters in the script). Flattened slashes, Claude Code's own `worktree-<name>` branch prefix, and a repo-name folder prefix don't count as a difference
- Reads the pull request with `gh` in the background and shows the last answer, so the statusline never waits on GitHub. It asks again every minute, or every 20 seconds while checks run
- Shows the first of these that applies to the pull request: a failed check, a merge conflict, requested changes, checks running, a draft, awaiting review, then ready to merge when GitHub says it can merge, else open. A merged one stays until you switch branches; a closed one is hidden
- Links the pull request to the failing check, the checks page, or the pull request itself, whichever you'd open next
- Asks with `gh`'s active account, then with the other github.com accounts signed in to `gh` (`gh auth login` adds one), and remembers the one that could see the repo
- Sends 24-bit color when `COLORTERM` is `truecolor` or `24bit`, so a terminal theme that restyles the 256-color palette can't mute or merge its colors; elsewhere it sends 256-color codes
- If `gh` can't read a pull request's checks, as with a fine-grained token without Checks access, it shows the rest
- Computes prompt cache warmth from `expires_at` against the clock rather than trusting the `warm` flag, which can lag when Claude Code re-runs the statusline at the moment of expiry
- Keeps each session's model name from showing in another session (works around a [Claude Code bug](https://github.com/anthropics/claude-code/issues/19570))
- Ignores garbled model names from Claude Code (like `Op.6`)


## Changelog

[CHANGELOG.md](CHANGELOG.md)


## Development

To work on it:

- [bats-core](https://bats-core.readthedocs.io/en/stable/installation.html) and `jq` for the test suite: `brew install bats-core jq` or `apt install bats jq`. The tests build their payloads with `jq`, so it's needed even when testing the binary
- Rust 1.89 or later to build the binary

Run the test suite against the shell script, and against the binary:

```bash
bats test/
cargo build --release && STATUSLINE_BIN=target/release/claude-code-statusline bats test/
cargo test
```

To try a local build in Codex, run `cargo build --release`, then register it and follow the [Codex CLI](#codex-cli) steps. Use a separate name to keep an installed copy.

```bash
codex mcp add statusline-dev -- "$PWD/target/release/claude-code-statusline" --codex
```

Both copies are called **claude-code-statusline** in `/statusline`. To be sure of the local one, choose it in `~/.codex/config.toml`, and put its options under `[mcp_servers.statusline-dev.env]`:

```toml
[tui]
status_line_provider = { server = "statusline-dev", tool = "statusline" }
```

Rebuild and restart Codex to pick up changes. Without `--auto-update`, a local build stays as it is. Debug builds skip automatic updates. When testing a release build with Claude Code, set `CLAUDE_STATUSLINE_NO_UPDATE=1`.

A release needs `version` in `Cargo.toml` to match its tag; publishing it runs `.github/workflows/release.yml`, which attaches a binary and `.sha256` per platform, plus `statusline.sh` and its `.sha256`.

Regenerate the README screenshots (needs Chrome or Chromium; set `CHROME=` to point at one if it isn't found):

```bash
screenshots/generate.sh            # all cases
screenshots/generate.sh default    # one case
```

Each case in `screenshots/generate.sh` feeds a hand-built payload to `statusline.sh` and renders the output in the style of Claude Code in Cursor's terminal. The `everything` and `icons-worktree` cases run the binary instead (built first, or set `STATUSLINE_BIN`), since only it shows the pull request.


## Contributing

[Issues and feature requests](https://github.com/levibe/statusline/issues)


## License

[MIT](LICENSE)
