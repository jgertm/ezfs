#!/usr/bin/env bash
# Writes the Deck's GPU, power, fan and temperature once each second as CSV lines, until it is stopped (fly.sh).
# Argument: the program's process ID, or nothing until fly.sh finds it in the file named by the second argument.
# The columns are seconds, busy_percent, power_mw, fan_rpm, temperature_mc, steam_gpu_ms and ours_gpu_ms.
# steam_gpu_ms and ours_gpu_ms are the GPU time that the kernel counts for Steam's interface and for the program, from
# the start of each process (/proc/<pid>/fdinfo, drm-engine-*). Gamescope's counters are closed to this user.
set -u
pid_file=$1
hwmon() { for h in /sys/class/hwmon/hwmon*; do [[ $(cat "$h/name") == "$1" ]] && echo "$h" && return; done; }
gpu=$(hwmon amdgpu)
deck=$(hwmon steamdeck_hwmon)
# The fdinfo files of these processes' DRM clients, one file for each client.
clients() {
  local pid f
  for pid in "$@"; do
    for f in /proc/"$pid"/fdinfo/*; do
      awk '/^drm-client-id:/ {id = $2} /^drm-engine-/ {e = 1} END {if (id != "" && e) print id, FILENAME}' "$f" 2>/dev/null
    done
  done | sort -u -k1,1 | cut -d' ' -f2
}
# Their GPU time, in ms.
gpu_ms() { [[ $# -gt 0 ]] && awk '/^drm-engine-/ {ns += $2} END {printf "%.1f", ns / 1e6}' "$@" 2>/dev/null; }
steam=$(clients $(pgrep -f steamwebhelper))
ours=""
echo "seconds,busy_percent,power_mw,fan_rpm,temperature_mc,steam_gpu_ms,ours_gpu_ms"
start=$(date +%s.%N)
while :; do
  [[ -z $ours ]] && pid=$(cat "$pid_file" 2>/dev/null) && [[ -n $pid ]] && ours=$(clients "$pid")
  printf "%s,%s,%s,%s,%s,%s,%s\n" "$(awk -v a="$start" -v b="$(date +%s.%N)" 'BEGIN {printf "%.1f", b - a}')" \
    "$(cat "$gpu/device/gpu_busy_percent" 2>/dev/null)" \
    "$(( $(cat "$gpu/power1_average" 2>/dev/null || echo 0) / 1000 ))" \
    "$(cat "$deck/fan1_input" 2>/dev/null)" \
    "$(cat "$gpu/temp1_input" 2>/dev/null)" \
    "$(gpu_ms $steam)" \
    "$(gpu_ms $ours)"
  sleep 1
done
