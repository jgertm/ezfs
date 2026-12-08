#!/bin/sh
# Times the scene page on this machine: the kit's Chrome on the GPU, the
# kit's server and site. Each run starts a new Chrome and a new server.
# The first run finds no compiled shaders; each later run finds those of
# the run before, as an action finds those of the action before.
#
# The page reports its start to the server (`telemetry`), which prints a
# line for each stage. The time of a run is from the start of Chrome to
# the line of the settled picture.
#
# Prints a line for each run, and then:
#   page: cold <ms> ms, warm <ms> ms, on <adapter>
# The warm time is the shortest of the later runs.
#
# probe.sh [<runs> [<seconds a run may take>]]. With EZFS_KIT_SOFTWARE
# set, Chrome draws on its software Vulkan and keeps its sandbox: for a
# test of the kit on a machine without a GPU (kit_test.py).
set -u
kit=$(cd "$(dirname "$0")" && pwd)
runs=${1:-3}
limit=${2:-60}
if [ -n "${EZFS_KIT_SOFTWARE:-}" ]; then
  draws="--enable-features=Vulkan --use-angle=swiftshader --use-vulkan=swiftshader --use-webgpu-adapter=swiftshader"
else
  # No sandbox on a rented machine: Chrome runs there in the worker's
  # container, as root, on the kit's own page (browser/src/lib.rs).
  draws="--no-sandbox --enable-features=Vulkan,VulkanFromANGLE,DefaultANGLEVulkan --use-angle=vulkan --use-vulkan=native --ignore-gpu-blocklist --disable-vulkan-surface --enable-dawn-features=disable_resource_suballocation"
fi
export LD_LIBRARY_PATH="$kit/libs/usr/lib/x86_64-linux-gnu:$kit/libs/lib/x86_64-linux-gnu"
export __GL_SHADER_DISK_CACHE=1
export __GL_SHADER_DISK_CACHE_PATH="$kit/driver"
export __GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1
rm -rf "$kit/driver" "$kit/profile" "$kit/telemetry"
mkdir -p "$kit/driver"
cold=
warm=
adapter=
run=1
while [ "$run" -le "$runs" ]; do
  log="$kit/server.$run.log"
  : > "$log"
  (cd "$kit/site" && exec "$kit/server" 0 --address 127.0.0.1 --telemetry-dir "$kit/telemetry") >> "$log" 2>&1 &
  server=$!
  port=
  n=0
  while [ -z "$port" ] && [ "$n" -lt 100 ]; do
    port=$(sed -n 's|^ezfs at http://localhost:\([0-9]*\)/.*|\1|p' "$log")
    [ -n "$port" ] || sleep 0.1
    n=$((n + 1))
  done
  if [ -z "$port" ]; then
    kill "$server" 2>/dev/null
    echo "run $run: the server did not start: $(tail -1 "$log")"
    exit 1
  fi
  began=$(date +%s%N)
  # shellcheck disable=SC2086 # the switches are words
  "$kit/chrome/chrome-headless-shell" --remote-debugging-port=0 --user-data-dir="$kit/profile" --window-size=1280,720 \
    --enable-unsafe-webgpu $draws \
    "http://localhost:$port/?@QUERY@&telemetry" > "$kit/chrome.$run.log" 2>&1 &
  chrome=$!
  said=
  while [ -z "$said" ] && [ $(( ($(date +%s%N) - began) / 1000000000 )) -lt "$limit" ] && kill -0 "$chrome" 2>/dev/null; do
    said=$(grep -m 1 -e ': settled ended' -e ' failed in ' "$log")
    [ -n "$said" ] || sleep 0.05
  done
  ms=$(( ($(date +%s%N) - began) / 1000000 ))
  kill "$chrome" "$server" 2>/dev/null
  wait "$chrome" "$server" 2>/dev/null
  case "$said" in
    *': settled ended'*) ;;
    '') echo "run $run: no settled picture in $ms ms: $(grep telemetry "$log" | tail -1); $(tail -1 "$kit/chrome.$run.log")"; exit 1 ;;
    *) echo "run $run: $said"; exit 1 ;;
  esac
  adapter=$(sed -n 's/.*: started, //p' "$log" | head -1 | sed 's/, [0-9]*x[0-9]* canvas.*//')
  renderer=$(sed -n 's/.*: renderer ended in \([0-9]*\) ms.*/\1/p' "$log" | head -1)
  echo "run $run: settled in $ms ms, renderer in $renderer ms"
  if [ "$run" -eq 1 ]; then
    cold=$ms
  elif [ -z "$warm" ] || [ "$ms" -lt "$warm" ]; then
    warm=$ms
  fi
  run=$((run + 1))
done
echo "page: cold $cold ms, warm ${warm:-$cold} ms, on $adapter"
