#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=60
# QD_MEM_MB=3000
# QD_THREADS=2-3
# Two full cargo builds of cocoa-way (parent state, HEAD): slow lane.
# The tests run against KosmicKrisp from the kk-dmabuf build and the pinned nixpkgs Vulkan loader.
set -uo pipefail
cd "$HOME"/Projects/forks/cocoa-way
pin=$(cat "$HOME"/Projects/forks/mesa/.worktrees/dev-tools/kk-dev-tools/nixpkgs.pin)
nix build --out-link "$QD_GCROOTS/vulkan-loader" "$pin#vulkan-loader" || exit 2
export DYLD_FALLBACK_LIBRARY_PATH="$QD_GCROOTS/vulkan-loader/lib"
export VK_DRIVER_FILES="$HOME/Projects/forks/mesa/.worktrees/kk-dmabuf/build/src/kosmickrisp/vulkan/kosmickrisp_mesa_devenv_icd.aarch64.json"
dev-tools/prove-dmabuf.sh a2e0bb21e7561e07da0b4c78119e9a006e81b8d9
