# claude-code-statusline

[![Release](https://img.shields.io/github/v/release/levibe/claude-code-statusline)](https://github.com/levibe/claude-code-statusline/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust binary](https://img.shields.io/badge/Binary-Rust-orange.svg)](src)
[![POSIX shell](https://img.shields.io/badge/Shell-POSIX-green.svg)](statusline.sh)
![macOS / Linux](https://img.shields.io/badge/macOS_|_Linux-compatible-lightgrey.svg)

A fast, clean and customizable Claude Code statusline, written in Rust. It shows branch, diff, model, context, throughput, pull request, rate limits, and prompt cache, with optional session name, machine name, project folder, and cost.

<img width="685" alt="A calm session: branch, diff, model, context, throughput" src="screenshots/default.png" />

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
| **Model** | Active Claude model |  |
| **Context** | Usage bar and percentage, where 100% is autocompact | Grey <35%, yellow-green 35%, yellow 50%, orange 75%, red 90% |
| **Throughput** | Tokens per minute | Grey <1k, yellow 1k, orange 5k, red 10k, violet 20k |
| **Pull request** | The branch's pull request and where it stands, linked | Binary only. Shown while the branch has one. Yellow checks running or awaiting review, red failed, orange conflict or changes requested, green ready to merge, purple merged, grey draft or open |
| **Rate limits** | 5-hour and 7-day usage, with time to reset | Shown on first use, when on pace to hit the limit, and at 75% and above. Grey <50%, yellow 50%, orange 75%, red 90% |
| **Prompt cache** | Time until the prompt cache goes cold, then `cache cold` | Shown in the last 15 minutes and once cold. Yellow from 15m, orange under 10m, red under 5m, blue when cold |

<img width="685" alt="Most indicators at once" src="screenshots/everything.png" />

*Most indicators at once: commits to push and pull, context near compaction, throughput in the top tier, the session cost, the pull request's checks running, both rate limit windows on pace, and the prompt cache about to go cold.*

Indicators without data are hidden rather than shown empty, and any indicator can be turned off. See [Configuration](#configuration).

### Off by default

Turn these on with `CLAUDE_STATUSLINE_SHOW` (see [Configuration](#configuration)):

| Indicator | Description |
|---|---|
| **Session name** | Claude Code session name, first on line 1 |
| **Host** | This machine's name, after the session name |
| **Project** | Project folder name, after the host |
| **Context window** | Size the context percentage is measured against, after it |
| **Cost** | Session cost in US dollars, last on line 1 |


## Install

Choose the binary or the shell script. Both look the same and use the same settings, except that only the binary shows the pull request:

- **Binary** (recommended): fast, needs no `jq`, and keeps itself up to date. With a 10 MB transcript, it redraws in about 30 ms, against 200 ms for the script. For macOS and Linux, on ARM or Intel/AMD.
- **Shell script**: one POSIX script you can read and change. Needs `jq`. Use it on systems the binary doesn't support, or if you'd rather not run a binary.

**1. Download one.**

The binary:

```bash
curl -fsSL https://raw.githubusercontent.com/levibe/claude-code-statusline/main/install.sh | sh
```

It goes in `~/.claude/statusline`, and the installer prints the settings to add next. To put it somewhere else, change the end of the command to `| CLAUDE_STATUSLINE_INSTALL=/path/to/file sh`.

Or the script:

```bash
curl -fsSL --create-dirs -o ~/.claude/statusline.sh https://github.com/levibe/claude-code-statusline/releases/latest/download/statusline.sh && chmod +x ~/.claude/statusline.sh
```

**2. Turn it on** in `~/.claude/settings.json`: add the `statusLine` entry below inside the file's outer `{ }`, or create the file with exactly this if you don't have one. For the script, make the command `~/.claude/statusline.sh`; for a binary somewhere else, use the path the installer printed.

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


## Updates

Each [release](https://github.com/levibe/claude-code-statusline/releases) has the binary for every platform and the matching `statusline.sh`; see the [changelog](CHANGELOG.md) for what changed.

The binary updates itself. Once a day it checks for a new release in the background, verifies it against its published checksum, and swaps it in, without slowing the statusline. For 15 minutes after an update (or a fresh install), line 2 ends with a green `✔ statusline` and the new version. It's a system notice, so `CLAUDE_STATUSLINE_HIDE` doesn't hide it.

- `~/.claude/statusline --update` updates right away
- `CLAUDE_STATUSLINE_NO_UPDATE=1` turns automatic updates off (set it the same way as `CLAUDE_STATUSLINE_HIDE`, below)

The script doesn't update itself: run its download command again to get the latest release. To follow `main` instead, clone the repo and link the script into place, then `git pull` to update:

```bash
git clone https://github.com/levibe/claude-code-statusline && ln -sf "$PWD/claude-code-statusline/statusline.sh" ~/.claude/statusline.sh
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
| `context` | Context usage bar and percentage |
| `tpm` | Throughput (tokens per minute) |
| `pr` | Pull request |
| `limits` | 5-hour and 7-day rate limits |
| `cache` | Prompt cache countdown and cold state |

Unknown names are ignored. A hidden indicator also skips the work behind it, so hiding `diff` avoids the git diff scan, hiding `tpm` avoids reading the session transcript, and hiding `pr` avoids calling `gh`.

Some indicators are off until you ask for them. Turn them on with `CLAUDE_STATUSLINE_SHOW`, a comma-separated list parsed the same way, set where you would set `CLAUDE_STATUSLINE_HIDE` (a name in both stays hidden):

| Name | Shows |
|---|---|
| `session` | Session name, first on line 1. Read from Claude Code's undocumented session files |
| `host` | This machine's name, after the session name: its computer name on macOS, its pretty hostname on Linux if set, else its hostname. Set `CLAUDE_STATUSLINE_HOST` to show a name of your own, such as `studio` |
| `dir` | Folder Claude Code started in (`~/` at home). If it started in a worktree, the main checkout's folder. After the host |
| `window` | Size the context percentage is measured against, after it (`20% of 400k`): the autocompact window, or the model's full window with autocompact off. Appears once the context is over 10% full |
| `cost` | Session cost, last on line 1. Claude Code's estimate at API prices, not what a subscription bills |

### Icons

<img width="685" alt="The session, host, folder, branch, model and throughput with Nerd Font icons" src="screenshots/icons-on.png" />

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
- [`jq`](https://jqlang.github.io/jq/): JSON parsing, for the shell script only
- Claude Code 2.1.251 or later for the prompt cache countdown
- Claude Code 2.1.336 or later to measure context against the autocompact window
- [`gh`](https://cli.github.com), signed in, for the pull request

`brew install git` or `apt install git`, plus `jq` for the script and `gh` (then `gh auth login`) for the pull request.

To work on it, you also need the tools in [Development](#development).


## How it works

- Tracks text diffs, untracked files, and binary file changes (binary files count as +1 added or -1 removed)
- Counts untracked lines up to 10k, then shows the total as a floor (`+10k+`), so huge untracked files don't slow it down
- Throughput counts tokens added to the conversation plus model output over the last 5 minutes of the transcript, subagents included; re-reading or re-caching existing context is not new work and does not count
- Works out `window` from the tokens in use and the percentage Claude Code sends, rounded to the likeliest size. An unusual size is approximate, and gets closer as the context fills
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

Debug builds never check for updates on their own (`--update` still works); release builds do, including ones you build yourself, so set `CLAUDE_STATUSLINE_NO_UPDATE=1` when testing one. A release needs `version` in `Cargo.toml` to match its tag; publishing it runs `.github/workflows/release.yml`, which attaches a binary and `.sha256` per platform, plus `statusline.sh` and its `.sha256`.

Regenerate the README screenshots (needs Chrome or Chromium; set `CHROME=` to point at one if it isn't found):

```bash
screenshots/generate.sh            # all cases
screenshots/generate.sh default    # one case
```

Each case in `screenshots/generate.sh` feeds a hand-built payload to `statusline.sh` and renders the output in the style of Claude Code in Cursor's terminal. The `everything` case runs the binary instead (built first, or set `STATUSLINE_BIN`), since only it shows the pull request.


## Contributing

[Issues and feature requests](https://github.com/levibe/claude-code-statusline/issues)


## License

[MIT](LICENSE)
