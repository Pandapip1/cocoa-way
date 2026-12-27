#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=5
# QD_MEM_MB=500
# Reproduces vendor/smithay from the pinned revision, backports and patches (including syncobj-backend.patch),
# writes it, records its tree hash in vendor/sources.toml and verifies the result.
set -uo pipefail
cd "$HOME"/Projects/forks/cocoa-way
pin=$(cat dev-tools/nixpkgs.pin)
nix build --out-link "$QD_GCROOTS/python" "$pin#python3" || exit 2
# The helper script is imported once for tree_hash; keep bytecode out of the repo.
export PYTHONDONTWRITEBYTECODE=1
py="$QD_GCROOTS/python/bin/python3"
"$py" -I scripts/vendor-smithay.py --source "$HOME"/Projects/forks/smithay --write || exit 1
hash=$("$py" -I -c 'import importlib.util as u, pathlib; s=u.spec_from_file_location("v","scripts/vendor-smithay.py"); m=u.module_from_spec(s); s.loader.exec_module(m); print(m.tree_hash(pathlib.Path("vendor/smithay")))') || exit 1
"$py" -I - "$hash" <<'PY' || exit 1
import re, sys
text = open("vendor/sources.toml").read()
open("vendor/sources.toml", "w").write(re.sub(r'tree_sha256 = "[0-9a-f]*"', f'tree_sha256 = "{sys.argv[1]}"', text))
PY
"$py" -I scripts/vendor-smithay.py || exit 1
"$py" -I scripts/vendor-smithay.py --source "$HOME"/Projects/forks/smithay
