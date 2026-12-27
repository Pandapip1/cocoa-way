#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=120
# QD_MEM_MB=3000
# QD_THREADS=2-3
# One cargo build per parent state plus HEAD: slow lane. Tests run on KosmicKrisp built at dev-tools/kk-pin.
set -uo pipefail
cd "$HOME"/Projects/forks/cocoa-way
pin=$(cat "$HOME"/Projects/forks/mesa/.worktrees/dev-tools/kk-dev-tools/nixpkgs.pin)
nix build --out-link "$QD_GCROOTS/vulkan-loader" "$pin#vulkan-loader" || exit 2
for out in pkg-config:pkgconf libxkbcommon.dev:xkbcommon-dev libxkbcommon:xkbcommon; do
  nix build --out-link "$QD_GCROOTS/${out#*:}" "$pin#${out%%:*}" || exit 2
done
export PATH="$QD_GCROOTS/pkgconf/bin:$PATH"
export PKG_CONFIG_PATH="$QD_GCROOTS/xkbcommon-dev/lib/pkgconfig"
export DYLD_FALLBACK_LIBRARY_PATH="$QD_GCROOTS/vulkan-loader/lib"
VK_DRIVER_FILES=$(dev-tools/kk-icd.sh) || exit 2
export VK_DRIVER_FILES
dev-tools/prove-dmabuf.sh 49a2a63a a2e0bb21e7561e07da0b4c78119e9a006e81b8d9 871fdb86eabfe0f756d6d7f073eebe15780a40a8 5ade3b9e8856091ec0da337fc7de87e7610de0f0 5b694edc04733be365386e53a98c74854b7eee14 0555c2a90f23621d01eaf6bc44502dc79172001b 804f773dbffc54494f30b2f46cf55585e80b53c5
