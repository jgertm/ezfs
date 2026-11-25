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
sed "s/@INFLIGHT@/$inflight/" >/etc/flightsim/nativelink.json5 <<'CONFIG'
@CONFIG@
CONFIG
if ! pgrep -x nativelink >/dev/null; then
  # At INFO it logs every call, which is 56,000 calls on a cold worker.
  RUST_LOG=warn setsid nohup /usr/local/bin/nativelink /etc/flightsim/nativelink.json5 \
    >>/var/log/nativelink.log 2>&1 </dev/null &
fi
echo "NativeLink, $inflight actions at a time, on $(nproc) cores"
