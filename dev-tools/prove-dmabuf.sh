#!/usr/bin/env bash
# Usage: prove-dmabuf.sh HEAD_COMMIT TEST_COMMIT...
# For each TEST_COMMIT the dmabuf tests must fail to build at that commit; then they must pass at HEAD_COMMIT.
# Both states build in worktrees at fixed commits, so the proof does not depend on the branch tip.
# Each parent state builds in its own worktree under .worktrees (own target dir), removed afterwards.
set -uo pipefail
root=$(git rev-parse --show-toplevel)
cd "$root" || exit 2
head_commit=$1
shift
for commit in "$@"; do
  wt=.worktrees/dmabuf-prove-parent-${QD_JOB:?run inside a queue job}
  git worktree add --detach "$wt" "$commit" >/dev/null || exit 2
  (cd "$wt" && cargo test dmabuf::) >"$wt.log" 2>&1
  parent_rc=$?
  git worktree remove --force "$wt"
  grep -B2 -A12 -E '^error|ERROR' "$wt.log" | head -80
  compile_error=0
  grep -q '^error\[E' "$wt.log" && compile_error=1
  rm -f "$wt.log"
  if [ "$parent_rc" -eq 0 ]; then echo "FAIL: dmabuf tests pass at $commit"; exit 1; fi
  if [ "$compile_error" -eq 0 ]; then echo "FAIL: build failed at $commit, but not on a Rust compile error"; exit 1; fi
  echo "ok: dmabuf tests fail at $commit (rc $parent_rc)"
done
wt=.worktrees/dmabuf-prove-head-${QD_JOB:?run inside a queue job}
git worktree add --detach "$wt" "$head_commit" >/dev/null || exit 2
(cd "$wt" && cargo test dmabuf::)
head_rc=$?
git worktree remove --force "$wt"
[ "$head_rc" -eq 0 ] || { echo "FAIL: dmabuf tests fail at $head_commit"; exit 1; }
