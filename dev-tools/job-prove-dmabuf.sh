#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=60
# QD_MEM_MB=3000
# QD_THREADS=2-3
# Two full cargo builds of cocoa-way (parent state, HEAD): slow lane.
cd "$HOME"/Projects/forks/cocoa-way
dev-tools/prove-dmabuf.sh dbaaab52ac0609d8efa477e945ef17b7fd43c9f5
