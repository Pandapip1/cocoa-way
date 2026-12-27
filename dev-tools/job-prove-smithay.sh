#!/usr/bin/env bash
# QD_PAUSE=rerun
# QD_EST_MIN=25
# QD_MEM_MB=2000
# QD_REMOTE=berry.pandapip1.com
# Smithay builds on berry (x86_64-linux); the lock file is generated here, where the network is.
cd "$HOME"/Projects/forks/cocoa-way
dev-tools/prove-smithay.sh 6329f5b21693c53b0370cc7f62523ea4d0a42073 46bdbf3c 61e0750a
