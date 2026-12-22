#!/usr/bin/env bats

load 'helpers'

# ─── Git integration ───

@test "git: shows branch name" {
  make_git_repo test-branch
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"⌥ test-branch"* ]] || false
}

@test "git: shows diff stats for tracked changes" {
  make_git_repo
  printf 'line1\nline2\nline3\n' > "$TEST_GIT_REPO/file.txt"
  git -C "$TEST_GIT_REPO" add file.txt
  git -C "$TEST_GIT_REPO" -c user.name=test -c user.email=test@test commit -m "add file" >/dev/null 2>&1
  printf 'changed\nline2\nline3\nnew\n' > "$TEST_GIT_REPO/file.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  # 2 insertions (changed, new), 1 deletion (line1), one space between
  [[ "$(plain)" == *" +2 -1 "* ]] || false
  # Green and red have their own RGB
  export COLORTERM=truecolor
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$output" == *$'\033[38;2;118;219;120m'"+2"*$'\033[38;2;255;79;75m'"-1"* ]] || false
}

@test "git: counts untracked file lines" {
  make_git_repo
  printf 'a\nb\nc\n' > "$TEST_GIT_REPO/untracked.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"+3"* ]] || false
}

@test "git: counts untracked lines from a subdirectory, wherever the process runs" {
  make_git_repo
  mkdir "$TEST_GIT_REPO/sub"
  printf '1\n2\n3\n4\n5\n' > "$TEST_GIT_REPO/sub/u.txt"
  cd "$BATS_TEST_TMPDIR"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO/sub"
  [[ "$(plain)" == *"+5"* ]] || false
}

@test "git: detached HEAD shows short SHA" {
  make_git_repo
  local sha
  sha=$(git -C "$TEST_GIT_REPO" rev-parse --short HEAD)
  git -C "$TEST_GIT_REPO" checkout --detach HEAD >/dev/null 2>&1
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"⌥ ${sha}"* ]] || false
}

@test "git: empty repo shows branch name" {
  TEST_GIT_REPO=$(mktemp -d)
  git -C "$TEST_GIT_REPO" init -b main >/dev/null 2>&1
  # No commits -- empty repo
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"⌥ main"* ]] || false
}

@test "git: no branch indicator outside git repo" {
  TEST_GIT_REPO=$(mktemp -d)
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" != *"⌥"* ]] || false
  [[ "$(plain)" == *"✦ Opus 4.6"* ]] || false
}

@test "git: main checkout uses the main-checkout glyph" {
  make_git_repo
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"⌥ main"* ]] || false
  [[ "$(plain)" != *"⧉"* ]] || false
}

@test "git: linked worktree uses the worktree glyph" {
  make_git_repo
  make_worktree feature -b feature
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ feature"* ]] || false
  [[ "$(plain)" != *"⌥"* ]] || false
  # Worktree folder matches the branch, so the name is not shown twice
  [[ "$(plain)" != *"feature feature"* ]] || false
}

@test "git: with plain glyphs, Rex gets an extra space after the worktree glyph" {
  make_git_repo
  make_worktree wt-alpha -b feature
  export TERM_PROGRAM=rex CLAUDE_STATUSLINE_ICONS=plain
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉  wt-alpha feature"* ]] || false
}

@test "git: Rex gets an extra space after the worktree glyph when the folder matches the branch" {
  make_git_repo
  make_worktree feature -b feature
  export TERM_PROGRAM=rex CLAUDE_STATUSLINE_ICONS=plain
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉  feature"* ]] || false
}

@test "git: with plain glyphs, Rex keeps one space after the main-checkout glyph" {
  make_git_repo
  export TERM_PROGRAM=rex CLAUDE_STATUSLINE_ICONS=plain
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"⌥ main"* ]] || false
}

@test "git: shows the worktree name alongside the branch when they differ" {
  make_git_repo
  make_worktree wt-alpha -b feature
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha feature"* ]] || false
}

@test "git: shows the worktree name from a subdir of the worktree" {
  make_git_repo
  make_worktree wt-alpha -b feature
  mkdir -p "$TEST_WORKTREE/src"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE/src"
  [[ "$(plain)" == *"⧉ wt-alpha feature"* ]] || false
}

@test "git: detached HEAD in a worktree still shows the worktree name" {
  make_git_repo
  make_worktree wt-alpha --detach
  local sha
  sha=$(git -C "$TEST_WORKTREE" rev-parse --short HEAD)
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha ${sha}"* ]] || false
}

@test "git: slashed branch is shown alongside the worktree name, not suppressed" {
  make_git_repo
  make_worktree foo -b feature/foo
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  # Folder "foo" != branch "feature/foo" even after flattening slashes, so both render
  [[ "$(plain)" == *"⧉ foo feature/foo"* ]] || false
}

@test "git: folder matching the branch with slashes flattened is not a divergence" {
  make_git_repo
  make_worktree feature-foo -b feature/foo
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ feature/foo"* ]] || false
  [[ "$(plain)" != *"feature-foo"* ]] || false
}

@test "git: Claude Code worktree (.claude/worktrees/<name> on worktree-<name>) is not a divergence" {
  make_git_repo
  make_worktree_at "$TEST_GIT_REPO/.claude/worktrees/foo" -b worktree-foo
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ worktree-foo"* ]] || false
  [[ "$(plain)" != *"foo worktree-foo"* ]] || false
}

@test "git: Claude Code worktree with a plus-joined name is not a divergence" {
  make_git_repo
  # Claude Code writes feature/auth as feature+auth in both the folder and the branch
  make_worktree_at "$TEST_GIT_REPO/.claude/worktrees/feature+auth" -b worktree-feature+auth
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ worktree-feature+auth"* ]] || false
  [[ "$(plain)" != *"feature+auth worktree-feature+auth"* ]] || false
}

@test "git: sibling folder prefixed with the repo name is not a divergence" {
  make_git_repo
  make_worktree_at "${TEST_GIT_REPO}-feature" -b feature
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ feature"* ]] || false
  [[ "$(plain)" != *"-feature feature"* ]] || false
}

@test "git: repo-prefixed sibling with flattened slashes is not a divergence" {
  make_git_repo
  make_worktree_at "${TEST_GIT_REPO}-fix-tpm" -b fix/tpm
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ fix/tpm"* ]] || false
  [[ "$(plain)" != *"-fix-tpm fix/tpm"* ]] || false
}

@test "git: repo-prefixed sibling on a different branch still shows both names" {
  make_git_repo
  make_worktree_at "${TEST_GIT_REPO}-feature" -b hotfix
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  # The folder is long enough to be middle-truncated, so match its kept tail
  [[ "$(plain)" == *"-feature hotfix"* ]] || false
  [[ "$(plain)" != *"⧉ hotfix"* ]] || false
}

@test "git: collision suffix on the folder is shown, so same-branch worktrees stay distinct" {
  make_git_repo
  make_worktree feature-2 -b feature
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ feature-2 feature"* ]] || false
}

@test "git: collision suffix plus flattened slashes still shows both names" {
  make_git_repo
  make_worktree fix-tpm-2 -b fix/tpm
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ fix-tpm-2 fix/tpm"* ]] || false
}

@test "git: digit-ending branch matching its folder exactly is not shown twice" {
  make_git_repo
  make_worktree fix-2 -b fix-2
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ fix-2"* ]] || false
  [[ "$(plain)" != *"fix-2 fix-2"* ]] || false
}

@test "git: long branch is middle-truncated when shown alongside the worktree name" {
  make_git_repo
  make_worktree wt-alpha -b feature/very-long-branch-name
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha feature/v…anch-name"* ]] || false
  [[ "$(plain)" != *"very-long-branch-name"* ]] || false
}

@test "git: long worktree name is middle-truncated too, keeping its collision suffix" {
  make_git_repo
  make_worktree feature-very-long-branch-name-2 -b feature/very-long-branch-name
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ feature-v…ch-name-2 feature/v…anch-name"* ]] || false
}

@test "git: truncation keeps a leading ticket id intact" {
  make_git_repo
  make_worktree wt-alpha -b PRO-14555-add-login-flow
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha PRO-14555…ogin-flow"* ]] || false
}

@test "git: multibyte branch truncates on character boundaries, not bytes" {
  make_git_repo
  make_worktree wt-alpha -b naïve-feature-branch-name
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha naïve-fea…anch-name"* ]] || false
}

@test "git: multibyte branch truncates on character boundaries in the C locale" {
  make_git_repo
  # ï sits at character 9, so a byte-counting cut lands inside it
  make_worktree wt-alpha -b abcdefghïjklmnopqrstuvwx
  LC_ALL=C run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha abcdefghï…pqrstuvwx"* ]] || false
}

@test "git: 19-char branch renders in full alongside the worktree name" {
  make_git_repo
  make_worktree wt-alpha -b abcdefghijklmnopqrs
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha abcdefghijklmnopqrs"* ]] || false
}

@test "git: 20-char branch is the shortest that truncates" {
  make_git_repo
  make_worktree wt-alpha -b abcdefghijklmnopqrst
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha abcdefghi…lmnopqrst"* ]] || false
}

@test "git: worktree name reflects the folder after git worktree move" {
  make_git_repo
  make_worktree wt-alpha -b feature
  # Internal git dir stays .git/worktrees/wt-alpha after the move; only
  # --show-toplevel tracks the new folder, which is why the script uses it
  git -C "$TEST_GIT_REPO" worktree move "$TEST_WORKTREE" "$TEST_GIT_REPO/.worktrees/wt-beta" >/dev/null 2>&1
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO/.worktrees/wt-beta"
  [[ "$(plain)" == *"⧉ wt-beta feature"* ]] || false
  [[ "$(plain)" != *"wt-alpha"* ]] || false
}

@test "git: shows diff stats alongside the worktree name" {
  make_git_repo
  make_worktree wt-alpha -b feature
  printf 'a\nb\n' > "$TEST_WORKTREE/untracked.txt"
  # Must run from repo dir: git ls-files outputs relative paths that grep reads from cwd
  cd "$TEST_WORKTREE"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == *"⧉ wt-alpha feature  +2"* ]] || false
}

@test "git: subdir of main checkout is not mistaken for a worktree" {
  make_git_repo
  mkdir -p "$TEST_GIT_REPO/subdir"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO/subdir"
  [[ "$(plain)" == *"⌥ main"* ]] || false
  [[ "$(plain)" != *"⧉"* ]] || false
}

@test "git: an untracked symlink to a FIFO doesn't hang the count" {
  make_git_repo
  mkfifo "$BATS_TEST_TMPDIR/pipe"
  ln -s "$BATS_TEST_TMPDIR/pipe" "$TEST_GIT_REPO/link"
  # Release valve: if the count blocks on the FIFO, these opens unblock each
  # read after 6s, so a regression fails on the elapsed time instead of
  # hanging. fd 3 is closed so bats doesn't wait for the valve.
  (sleep 6; for _ in 1 2 3 4 5 6; do : 4<> "$BATS_TEST_TMPDIR/pipe"; sleep 1; done) \
    >/dev/null 2>&1 3>&- &
  local started=$SECONDS
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [ $((SECONDS - started)) -lt 5 ]
  [ "$status" -eq 0 ]
  [[ "$(plain)" == *"+1"* ]] || false
}

@test "git: a git that echoes --path-format back (before 2.31) isn't read as a worktree" {
  make_git_repo
  mkdir "$BATS_TEST_TMPDIR/oldgit"
  real_git=$(command -v git)
  cat > "$BATS_TEST_TMPDIR/oldgit/git" <<SH
#!/bin/sh
for arg; do
  [ "\$arg" = --path-format=absolute ] && old=1
done
if [ -n "\${old:-}" ]; then
  echo --path-format=absolute
  for arg; do [ "\$arg" = --path-format=absolute ] || set -- "\$@" "\$arg"; shift; done
fi
exec "$real_git" "\$@"
SH
  chmod +x "$BATS_TEST_TMPDIR/oldgit/git"
  PATH="$BATS_TEST_TMPDIR/oldgit:$PATH" run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"main"* ]] || false
  [[ "$(plain)" != *"⧉"* ]] || false
}

@test "git: a file named HEAD in a repo with no commits isn't diffed as HEAD" {
  TEST_GIT_REPO=$(mktemp -d)
  git -C "$TEST_GIT_REPO" init -b main >/dev/null 2>&1
  printf 'x\n' > "$TEST_GIT_REPO/HEAD"
  git -C "$TEST_GIT_REPO" add HEAD
  printf 'x\ny\n' > "$TEST_GIT_REPO/HEAD"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *"main"* ]] || false
  [[ "$(plain)" != *"+1"* ]] || false
}

@test "git: an untracked file named like an option is counted, not passed to grep as a flag" {
  make_git_repo
  printf 'a\nb\n' > "$TEST_GIT_REPO/-r"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +2 "* ]] || false
}

@test "git: untracked text that isn't valid UTF-8 is counted in full" {
  make_git_repo
  printf 'one\ncaf\351\nthree\nfour\n' > "$TEST_GIT_REPO/latin1.txt"
  LC_ALL=C.UTF-8 LANG=C.UTF-8 run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +4 "* ]] || false
}

@test "git: a tracked binary file counts +1 when changed and -1 when deleted" {
  make_git_repo
  printf 'a\0b' > "$TEST_GIT_REPO/changed.bin"
  printf 'c\0d' > "$TEST_GIT_REPO/gone.bin"
  git -C "$TEST_GIT_REPO" add changed.bin gone.bin
  git -C "$TEST_GIT_REPO" -c user.name=test -c user.email=test@test commit -m bins >/dev/null 2>&1
  printf 'e\0f' > "$TEST_GIT_REPO/changed.bin"
  rm "$TEST_GIT_REPO/gone.bin"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +1 -1 "* ]] || false
}

@test "git: untracked lines past 10000 show as a floor" {
  make_git_repo
  seq 1 10001 > "$TEST_GIT_REPO/big.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +10k+ "* ]] || false
}

@test "git: a capped count keeps tracked deletions" {
  make_git_repo
  printf 'line1\nline2\n' > "$TEST_GIT_REPO/file.txt"
  git -C "$TEST_GIT_REPO" add file.txt
  git -C "$TEST_GIT_REPO" -c user.name=test -c user.email=test@test commit -m "add file" >/dev/null 2>&1
  printf 'changed\nline2\nnew\n' > "$TEST_GIT_REPO/file.txt"
  seq 1 10001 > "$TEST_GIT_REPO/big.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +10k+ -1 "* ]] || false
}

@test "git: exactly 10000 untracked lines aren't capped" {
  make_git_repo
  seq 1 10000 > "$TEST_GIT_REPO/big.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == *" +10000 "* ]] || false
  [[ "$(plain)" != *"k+"* ]] || false
}

# ─── Ahead / behind upstream ───

# Empty commits on the current branch of $TEST_GIT_REPO ($1 = how many)
commit_n() {
  local i=0
  while [ "$i" -lt "$1" ]; do
    i=$((i + 1))
    git -C "$TEST_GIT_REPO" -c user.name=test -c user.email=test@test commit --allow-empty -m "$(git -C "$TEST_GIT_REPO" branch --show-current) $i" >/dev/null 2>&1
  done
}

# main tracks a local branch "up"; main gains $1 commits, up gains $2
make_tracking_repo() {
  make_git_repo
  git -C "$TEST_GIT_REPO" branch up
  git -C "$TEST_GIT_REPO" branch -u up >/dev/null 2>&1
  commit_n "$1"
  git -C "$TEST_GIT_REPO" checkout -q up
  commit_n "$2"
  git -C "$TEST_GIT_REPO" checkout -q main
}

@test "git: shows commits not pushed" {
  make_tracking_repo 2 0
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main ↑2  ✦"* ]] || false
}

@test "git: shows commits not pulled" {
  make_tracking_repo 0 3
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main ↓3  ✦"* ]] || false
}

@test "git: shows both when the branch has diverged" {
  make_tracking_repo 2 1
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main ↑2 ↓1  ✦"* ]] || false
}

@test "git: nothing when in step with the upstream" {
  make_tracking_repo 0 0
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main  ✦"* ]] || false
}

@test "git: nothing without an upstream" {
  make_git_repo
  commit_n 2
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main  ✦"* ]] || false
}

@test "git: the counts sit before the diff" {
  make_tracking_repo 1 0
  printf 'a\n' > "$TEST_GIT_REPO/new.txt"
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" == "⌥ main ↑1  +1  ✦"* ]] || false
}

@test "git: hiding the branch hides the counts" {
  make_tracking_repo 2 1
  CLAUDE_STATUSLINE_HIDE=branch run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" != *"↑"* ]] || false
  [[ "$(plain)" != *"↓"* ]] || false
}

@test "git: the counts follow the branch in a worktree pair" {
  make_git_repo
  make_worktree wt -b feature
  git -C "$TEST_WORKTREE" branch -u main >/dev/null 2>&1
  git -C "$TEST_WORKTREE" -c user.name=test -c user.email=test@test commit --allow-empty -m "wt 1" >/dev/null 2>&1
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_WORKTREE"
  [[ "$(plain)" == "⧉ wt feature ↑1  ✦"* ]] || false
}

@test "git: nothing on a detached HEAD" {
  make_tracking_repo 2 1
  git -C "$TEST_GIT_REPO" checkout -q --detach HEAD
  run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 "$TEST_GIT_REPO"
  [[ "$(plain)" != *"↑"* ]] || false
  [[ "$(plain)" != *"↓"* ]] || false
}

@test "git: a Git that hangs doesn't hold up the rest in the binary" {
  [ -n "${STATUSLINE_BIN:-}" ] || skip "the script has no time limit"
  mkdir "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nsleep 20\n' > "$BATS_TEST_TMPDIR/bin/git"
  chmod +x "$BATS_TEST_TMPDIR/bin/git"
  local start=$SECONDS
  PATH="$BATS_TEST_TMPDIR/bin:$PATH" run run_sl "Opus 4.6" 25 "$TEST_SID" 60000 5000 3000 /tmp
  [ $((SECONDS - start)) -le 5 ]
  [ "$(plain)" = '✦ Opus 4.6  █░░░░ 25%' ]
}
