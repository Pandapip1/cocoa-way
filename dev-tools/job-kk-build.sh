#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=170
# QD_MEM_MB=2500
# QD_THREADS=2-3
# Warms the pinned KosmicKrisp build (first build is a full Mesa build, over the normal-lane cap).
cd "$HOME"/Projects/forks/cocoa-way
dev-tools/kk-icd.sh
