#!/usr/bin/env bash
# Says whether the Deck is fit for a timed flight, as key=value lines (run.py reads them).
# It changes nothing. Argument: seconds to watch the controls for activity.
set -u
export DISPLAY=:0 XDG_RUNTIME_DIR=/run/user/$(id -u)
here=$(dirname "$0")
echo "ac=$(cat /sys/class/power_supply/ACAD/online 2>/dev/null)"
echo "battery=$(cat /sys/class/power_supply/BAT1/status 2>/dev/null)"
echo "capacity=$(cat /sys/class/power_supply/BAT1/capacity 2>/dev/null)"
echo "display=$(cat /sys/class/drm/card*-eDP-1/dpms 2>/dev/null | head -1)"
echo "focused=$(xprop -root GAMESCOPE_FOCUSED_APP 2>/dev/null | sed -n 's/.*= //p')"
echo "fps_limit=$(xprop -root GAMESCOPE_FPS_LIMIT 2>/dev/null | sed -n 's/.*= //p')"
echo "refresh=$(xrandr --current 2>/dev/null | awk '/\*/ {for (i = 2; i <= NF; i++) if ($i ~ /\*/) {sub(/[*+]+/, "", $i); print $i; exit}}')"
echo "games=$(pgrep -fc 'reaper SteamLaunch')"
# Programs of ours: an executable whose path names ezfs or flightsim.
ours=""
for p in /proc/[0-9]*; do
  exe=$(readlink "$p/exe" 2>/dev/null) || continue
  case "$exe" in *ezfs*|*flightsim*) ours="$ours ${p#/proc/}:$(basename "$exe")";; esac
done
echo "ours=${ours# }"
echo "load=$(cut -d' ' -f1-3 /proc/loadavg)"
echo "performance=$(cat /sys/class/drm/card*/device/power_dpm_force_performance_level 2>/dev/null | head -1)"
echo "temperature=$(cat /sys/class/drm/card*/device/hwmon/hwmon*/temp1_input 2>/dev/null | head -1)"
for h in /sys/class/hwmon/hwmon*; do
  case $(cat "$h/name") in
    steamdeck_hwmon) echo "fan_rpm=$(cat "$h/fan1_input" 2>/dev/null)";;
    amdgpu) echo "power_mw=$(( $(cat "$h/power1_average" 2>/dev/null || echo 0) / 1000 ))";;
  esac
done
echo "uptime=$(cut -d' ' -f1 /proc/uptime)"
python3 "$here/input_watch.py" "${1:-10}"
