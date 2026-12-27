#!/usr/bin/env bash
# Builds KosmicKrisp at the commit in dev-tools/kk-pin and prints the path of an ICD manifest that
# points at a copy of the driver inside this job's own $QD_GCROOTS. Run inside a queue job.
# The build tree lives in the pinned Mesa worktree (one owner, incremental); no other agent's build is used.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
{ read -r pin; read -r merged; } < "$here/kk-pin"
mesa="$HOME/Projects/forks/mesa"
wt="$mesa/.worktrees/kk-pinned"
tools="$mesa/.worktrees/dev-tools/kk-dev-tools"
: "${QD_GCROOTS:?run inside a queue job}"
# kk-pin line 1: kk-dmabuf commit; line 2: kk-physical-device-drm commit, merged locally (never pushed).
[ -d "$wt" ] || git -C "$mesa" worktree add --detach "$wt" "$pin" >&2
if ! git -C "$wt" merge-base --is-ancestor "$pin" HEAD || ! git -C "$wt" merge-base --is-ancestor "$merged" HEAD; then
  git -C "$wt" checkout --detach "$pin" >&2
  git -C "$wt" merge --no-edit --no-ff "$merged" >&2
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
