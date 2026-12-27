#!/usr/bin/env bash
# Builds KosmicKrisp at the commit in dev-tools/kk-pin and prints the path of an ICD manifest that
# points at a copy of the driver inside this job's own $QD_GCROOTS. Run inside a queue job.
# The build tree lives in the pinned Mesa worktree (one owner, incremental); no other agent's build is used.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mapfile -t pins < "$here/kk-pin"
pin=${pins[0]}
mesa="$HOME/Projects/forks/mesa"
wt="$mesa/.worktrees/kk-pinned"
tools="$mesa/.worktrees/dev-tools/kk-dev-tools"
: "${QD_GCROOTS:?run inside a queue job}"
# kk-pin line 1: the kk-dmabuf commit; the other lines are kk-physical-device-drm commits cherry-picked on top, in order, never pushed.
[ -d "$wt" ] || git -C "$mesa" worktree add --detach "$wt" "$pin" >&2
# The worktree is reused only when it is exactly what this pin file produced: same pin file, same resulting commit.
state_file="$(git -C "$wt" rev-parse --absolute-git-dir)/kk-pin-applied"
pin_hash=$(shasum -a 256 "$here/kk-pin" | cut -d' ' -f1)
if [ "$(cat "$state_file" 2>/dev/null)" != "$pin_hash $(git -C "$wt" rev-parse HEAD)" ]; then
  git -C "$wt" checkout --detach "$pin" >&2
  for commit in "${pins[@]:1}"; do
    # The pinned worktree's commits are scratch: unsigned, so no signing agent is needed in a job.
    git -C "$wt" -c commit.gpgsign=false cherry-pick "$commit" >&2 || {
      if git -C "$wt" status --porcelain | grep -Eq '^(UU|AA|DU|UD|AU|UA) '; then reason=conflicts; else reason=failed; fi
      git -C "$wt" status --short >&2
      git -C "$wt" cherry-pick --abort
      echo "cherry-pick of $commit $reason" >&2
      exit 2
    }
  done
  echo "$pin_hash $(git -C "$wt" rev-parse HEAD)" > "$state_file"
fi
[ -f "$wt/build/build.ninja" ] || "$tools/setup.sh" "$wt" >&2
"$tools/env.sh" meson compile -C "$wt/build" -j "${QD_NCPU:?}" vulkan_kosmickrisp kosmickrisp_mesa_devenv_icd >&2
out="$QD_GCROOTS/kk"
mkdir -p "$out"
cp "$wt/build/src/kosmickrisp/vulkan/libvulkan_kosmickrisp.dylib" "$out/"
python3 -I - "$wt/build/src/kosmickrisp/vulkan/kosmickrisp_mesa_devenv_icd.aarch64.json" "$out" <<'PY' >&2
import json, sys
src, out = sys.argv[1:]
manifest = json.load(open(src))
manifest["ICD"]["library_path"] = out + "/libvulkan_kosmickrisp.dylib"
json.dump(manifest, open(out + "/icd.json", "w"))
PY
echo "$out/icd.json"
