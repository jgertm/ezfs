#!/bin/bash
# Run by the keeper over SSH once src/onstart.sh is done: starts
# NativeLink on the loopback interface, with the configuration below.
set -eu
mkdir -p /etc/flightsim /root/nativelink
# Chrome on the GPU is mostly waiting, but loads the CPU while it
# compiles the page's wasm and decodes terrain: two actions for every
# four cores, at least two, at most eight.
inflight=$(( $(nproc) / 2 ))
inflight=$(( inflight < 2 ? 2 : inflight > 8 ? 8 : inflight ))
# The container may hold fewer threads than that takes. An action is a
# server and a Chrome, whose thread pools grow with the cores: 103
# threads were counted for one scene on 24 cores, taken here as 30 and
# three a core; a browser test was counted at 118. Those are what was
# seen four times a second, not the most there were, and NativeLink's
# own threads grow with its work. With eight at once on a host that
# allows 768, and then with five, threads could not be started and
# servers and Chromes died. So allow each action twice what was counted.
allowed=$(cat /sys/fs/cgroup/pids.max 2>/dev/null || cat /sys/fs/cgroup/pids/pids.max 2>/dev/null || echo max)
if [ "$allowed" != max ]; then
  fits=$(( allowed / (2 * (30 + 3 * $(nproc))) ))
  inflight=$(( fits < 1 ? 1 : fits < inflight ? fits : inflight ))
fi
sed "s/@INFLIGHT@/$inflight/" >/etc/flightsim/nativelink.json5 <<'CONFIG'
@CONFIG@
CONFIG
if ! pgrep -x nativelink >/dev/null; then
  # At INFO it logs every call, which is 56,000 calls on a cold worker.
  RUST_LOG=warn setsid nohup /usr/local/bin/nativelink /etc/flightsim/nativelink.json5 \
    >>/var/log/nativelink.log 2>&1 </dev/null &
fi
echo "NativeLink, $inflight actions at a time, on $(nproc) cores with $allowed threads allowed"
