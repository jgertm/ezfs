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
mkdir -p /etc/ezfs /root/nativelink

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
# One browser action for every three CPUs, between two and twelve: an
# action alone keeps 2 to 3.5 CPUs busy (a page's main thread, Chrome's
# GPU process, and the other threads in bursts). With more actions the
# container goes over its CPU quota, and the kernel stops it for the
# rest of each period: a quarter of the periods with an action for
# every CPU, a seventh with one for every two, and a page then takes
# three to eight times as long.
inflight=$(( cpus / 3 ))
inflight=$(( inflight < 2 ? 2 : inflight > 12 ? 12 : inflight ))
# Reserve 1280 MiB of GPU memory per browser action for the page and driver.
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
sed "s/@INFLIGHT@/$inflight/" >/etc/ezfs/nativelink.json5 <<'CONFIG'
@CONFIG@
CONFIG
if ! pgrep -x nativelink >/dev/null; then
  # At INFO it logs every call, which is 56,000 calls on a cold worker.
  RUST_LOG=warn setsid nohup /usr/local/bin/nativelink /etc/ezfs/nativelink.json5 \
    >>/var/log/nativelink.log 2>&1 </dev/null &
fi
# What a unit of work takes here, ms, done as a page's main thread does
# it: in bursts with short sleeps between, for three seconds. A steady
# loop does not tell hosts apart: a core's clock rises under it, and
# stays low under bursts; and the clock an offer gives is the highest
# the CPU reaches, not the one its tenants get.
unit=$(python3 -c '
import time
def work():
    s = 0
    for i in range(20000): s += i * i
done = 0; spent = 0.0; end = time.perf_counter() + 3.0
while time.perf_counter() < end:
    a = time.perf_counter(); work(); spent += time.perf_counter() - a; done += 1
    time.sleep(0.002)
print("%.2f" % (spent / done * 1000))
')
echo "NativeLink, $inflight actions at a time, on $cpus CPUs ($cores cores), a GPU of $vram MiB, with $allowed threads allowed, $ACTION an action and $RESERVED besides; a unit of work in $unit ms"
