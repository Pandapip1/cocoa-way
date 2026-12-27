#!/usr/bin/env bash
# Usage: prove-dmabuf.sh TEST_COMMIT. The dmabuf tests must fail to build at TEST_COMMIT and pass at HEAD.
# Each state builds in its own worktree under .worktrees (own target dir); the parent worktree is removed at the end.
set -uo pipefail
root=$(git rev-parse --show-toplevel)
cd "$root" || exit 2
wt=.worktrees/dmabuf-prove-parent
git worktree add --detach "$wt" "$1" >/dev/null || exit 2
(cd "$wt" && cargo test dmabuf::) >"$wt.log" 2>&1
parent_rc=$?
git worktree remove --force "$wt"
tail -15 "$wt.log"
rm -f "$wt.log"
if [ "$parent_rc" -eq 0 ]; then echo "FAIL: dmabuf tests pass at $1"; exit 1; fi
echo "ok: dmabuf tests fail at $1 (rc $parent_rc)"
cargo test dmabuf:: || { echo "FAIL: dmabuf tests fail at HEAD"; exit 1; }
