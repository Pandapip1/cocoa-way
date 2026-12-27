#!/usr/bin/env bash
# Usage: prove-smithay.sh BASE_COMMIT TEST_COMMIT [HEAD_COMMIT]
# Builds and tests ~/Projects/forks/smithay with backend_drm + wayland_frontend on the builder (x86_64-linux via the queue's remote lane).
# BASE_COMMIT must pass; TEST_COMMIT must fail on a Rust compile error; HEAD_COMMIT, when given, must pass.
# Run inside a queue job; it needs $QD_GCROOTS.
set -uo pipefail
: "${QD_GCROOTS:?run inside a queue job}"
here=$(cd "$(dirname "$0")" && pwd)
repo="$HOME/Projects/forks/smithay"
lock="$QD_GCROOTS/Cargo.lock"

check() { # commit -> rc, log in $QD_GCROOTS/log
  local commit=$1 wt="$repo/.worktrees/prove-$1"
  git -C "$repo" worktree add --detach "$wt" "$commit" >/dev/null || return 2
  nix build --impure --out-link "$QD_GCROOTS/result-$commit" -L --expr \
    "import $here/smithay-check.nix { src = $wt; lock = $lock; }" >"$QD_GCROOTS/log" 2>&1
  local rc=$?
  git -C "$repo" worktree remove --force "$wt"
  return $rc
}

lockwt="$repo/.worktrees/prove-lock"
git -C "$repo" worktree add --detach "$lockwt" "${3:-$2}" >/dev/null || exit 2
cargo generate-lockfile --manifest-path "$lockwt/Cargo.toml" >&2 || exit 2
cp "$lockwt/Cargo.lock" "$lock"
git -C "$repo" worktree remove --force "$lockwt"

check "$1" || { tail -40 "$QD_GCROOTS/log"; echo "FAIL: base $1 does not pass"; exit 1; }
echo "ok: base $1 passes"
check "$2"; rc=$?
if [ "$rc" -eq 0 ]; then echo "FAIL: tests pass at $2"; exit 1; fi
grep -q 'error\[E' "$QD_GCROOTS/log" || { tail -40 "$QD_GCROOTS/log"; echo "FAIL: $2 failed, but not on a Rust compile error"; exit 1; }
grep 'error\[E' -A6 "$QD_GCROOTS/log" | head -40
echo "ok: tests fail to compile at $2"
if [ -n "${3:-}" ]; then
  check "$3" || { tail -40 "$QD_GCROOTS/log"; echo "FAIL: head $3 does not pass"; exit 1; }
  echo "ok: head $3 passes"
fi
