#!/bin/bash
# Run by the keeper over SSH once src/onstart.sh is done: starts
# NativeLink on the loopback interface, with the configuration below.
# Its last line is what the keeper logs. It fails, and the keeper turns
# the host down, if the container cannot run MIN_INFLIGHT actions at once
# (two for the shared pool, one for the bench pool); MAX_INFLIGHT, if not
# 0, is the most it runs at once (one for the bench pool).
MIN_INFLIGHT=@MIN_INFLIGHT@
MAX_INFLIGHT=@MAX_INFLIGHT@
set -eu
mkdir -p /etc/flightsim /root/nativelink

# The CPUs the container may use: its cores, or fewer if its CPU quota
# says so, in cgroup v2's cpu.max or v1's cpu.cfs_quota_us (-1 for
# none). Hosts of 48 and 24 cores gave containers quotas of 7.7 and 5.8.
cores=$(nproc)
if [ -r /sys/fs/cgroup/cpu.max ]; then
  quota=$(cat /sys/fs/cgroup/cpu.max)
elif [ -r /sys/fs/cgroup/cpu/cpu.cfs_quota_us ]; then
  quota="$(cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us) $(cat /sys/fs/cgroup/cpu/cpu.cfs_period_us)"
else
  quota=max
fi
cpus=$cores
if [ "${quota%% *}" != max ] && [ "${quota%% *}" != -1 ]; then
  set -- $quota
  cpus=$(( ($1 + $2 - 1) / $2 ))
  cpus=$(( cpus < cores ? cpus : cores ))
fi
# Chrome on the GPU is mostly waiting, but loads the CPU while it
# compiles the page's wasm and decodes terrain: an action for every CPU,
# at least two, at most twelve. Measured 2026-11-27 on 14 CPUs, the 55
# scenes of the gallery: 3 at a time drew 8.1 a minute, each in 22 s;
# 6, 15.2 a minute in 23 s; 12, 21.9 a minute in 30 s. (Until then it
# was an action for every two CPUs, at most eight.)
inflight=$cpus
inflight=$(( inflight < 2 ? 2 : inflight > 12 ? 12 : inflight ))
# And no more than the GPU's memory holds: an action for every 1.25 GiB
# (1,280 MiB). Since the renderer frees what it drops and an action is
# one Chrome, the worst action, a shard of //app:start_test, holds 988
# MiB and the driver 43 MiB for it besides (measured 2026-11-28 with
# FLIGHTSIM_GPU_PEAK, browser/src/lib.rs); a fifth over that for other
# hosts' drivers and a world that grows. Before then it was 1.5 GiB:
# A Chrome that draws a batch of the gallery holds 0.8 to 1.5 GiB of the
# GPU's memory by nvidia-smi, which browser/src/lib.rs prints as each
# Chrome ends (measured 2026-11-28: nine Chromes of 776 to 1,470 MiB,
# 11,910 of 12,288 MiB used with one suite running): several times what
# the page counts as its own, at most 560 MiB (the largest budget in
# gallery/BUILD.bazel). Twelve at a time on a card of 8 GiB ran it out,
# and Chrome reported "Out of Memory" to the page and the pictures came
# out black; then an action for every GiB did on a card of 12 GiB, once
# clouds and the lights of the night had made the pages larger.
vram=$(nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits 2>/dev/null | head -1)
case "$vram" in
  ''|*[!0-9]*) echo "nvidia-smi does not say how much memory the GPU has" >&2; exit 3 ;;
esac
held=$(( vram / 1280 ))
inflight=$(( held < inflight ? held : inflight ))

# The container counts threads against a limit (pids.max), and every
# thread and process in it counts. An action is a test or a scene, its
# server and at most two Chromes at once, each Chrome given at most 8
# CPUs (browser/src/lib.rs, WORKER_CPUS), the server a fixed number of
# threads (server/src/main.rs): at most ACTION threads, measured
# (src/worker.rs). NativeLink's runtime is tokio's with its defaults
# (src/bin/nativelink.rs, v1.9.0): a worker thread for each CPU, and
# for file calls a pool of up to 512 threads, which a burst of calls
# fills (523 threads were counted in NativeLink at Bazel's first upload)
# and which nothing in its configuration bounds. RESERVED is the rest:
# NativeLink's other threads, sshd and the shells.
ACTION=@ACTION@
RESERVED=$(( @RESERVED@ + 512 + cpus ))
allowed=$(cat /sys/fs/cgroup/pids.max 2>/dev/null || cat /sys/fs/cgroup/pids/pids.max 2>/dev/null || echo max)
if [ "$allowed" != max ]; then
  fits=$(( (allowed - RESERVED) / ACTION ))
  if [ "$fits" -lt "$MIN_INFLIGHT" ]; then
    echo "$allowed threads allowed leave room for $fits actions of $ACTION threads beside $RESERVED; $MIN_INFLIGHT are needed" >&2
    exit 3
  fi
  inflight=$(( fits < inflight ? fits : inflight ))
fi
# Set, MAX_INFLIGHT is the number, whatever the CPUs: only the threads
# bound it.
if [ "$MAX_INFLIGHT" -gt 0 ]; then
  inflight=$MAX_INFLIGHT
  [ -n "${fits:-}" ] && [ "$fits" -lt "$inflight" ] && inflight=$fits
fi
sed "s/@INFLIGHT@/$inflight/" >/etc/flightsim/nativelink.json5 <<'CONFIG'
@CONFIG@
CONFIG
if ! pgrep -x nativelink >/dev/null; then
  # At INFO it logs every call, which is 56,000 calls on a cold worker.
  RUST_LOG=warn setsid nohup /usr/local/bin/nativelink /etc/flightsim/nativelink.json5 \
    >>/var/log/nativelink.log 2>&1 </dev/null &
fi
echo "NativeLink, $inflight actions at a time, on $cpus CPUs ($cores cores), a GPU of $vram MiB, with $allowed threads allowed, $ACTION an action and $RESERVED besides"
