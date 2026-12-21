#!/usr/bin/env bash
# Flies one route on the Deck and keeps what it measured in out/<name>/ (run.py).
# Arguments: name, seconds, size, query, then the program's other arguments (run.py, `recorder`).
# The program is ./ezfs-native beside this script.
# EZFS_FIND_WINDOW=child finds the window by the program's process, not timeout's (run.py --find-window).
# EZFS_PANEL_SHOT=S writes gamescope's focus state and a screenshot of the panel S seconds in.
# EZFS_SHADER_STATS=1 has RADV write each compiled shader's registers and size to stderr.log, its cache off.
# EZFS_SAMPLE=1 writes the GPU, power, fan and temperature once each second to samples.csv (sample.sh).
set -u
here=$(cd "$(dirname "$0")" && pwd)
name=$1 seconds=$2 size=$3 query=$4
shift 4
case "$name" in *[!a-zA-Z0-9_-]*|'') echo "bad route name" >&2; exit 2;; esac
out=$here/out/$name
rm -rf "$out"
mkdir -p "$out/data"
export DISPLAY=:0 XDG_RUNTIME_DIR=/run/user/$(id -u)
# Its own data: the log and the saved fidelity start empty and are not the installed game's.
export XDG_DATA_HOME=$out/data
[[ -n ${EZFS_SHADER_STATS:-} ]] && export RADV_DEBUG=shaderstats,nocache
python3 "$here/input_watch.py" "$((seconds + 15))" > "$out/input.txt" &
watcher=$!
timeout --foreground --signal=TERM --kill-after=5 "$((seconds + 60))" \
  "$here/ezfs-native" --size "$size" --present-mode fifo --query "$query" \
  --frame-log "$out/frames.csv" --stop-after "$seconds" "$@" > "$out/stdout.log" 2> "$out/stderr.log" &
runner=$!
if [[ -n ${EZFS_SAMPLE:-} ]]; then
  bash "$here/sample.sh" "$out/pid" > "$out/samples.csv" 2> /dev/null &
  sampler=$!
fi
# Gamescope shows the window as a game's only with a game's property: these die with the window.
if [[ -n ${EZFS_PANEL_SHOT:-} ]]; then
  # gamescopectl focus_info writes gamescope's own account of the focus to its journal.
  (sleep "$EZFS_PANEL_SHOT"
   xprop -root GAMESCOPE_FOCUSED_WINDOW GAMESCOPE_FOCUSED_APP GAMESCOPE_FOCUSABLE_WINDOWS GAMESCOPE_FOCUSABLE_APPS > "$out/focus_info.txt" 2>&1
   since=$(date "+%Y-%m-%d %H:%M:%S")
   gamescopectl focus_info > /dev/null 2>&1
   sleep 1
   journalctl --user --since "$since" -o cat 2>/dev/null | grep "focus:" >> "$out/focus_info.txt"
   gamescopectl screenshot "$out/panel.png" > /dev/null 2>&1) &
fi
for _ in $(seq 1 200); do
  [[ -s $out/pid ]] || pgrep -P "$runner" | head -1 > "$out/pid"
  if [[ ${EZFS_FIND_WINDOW:-runner} == child ]]; then pid=$(pgrep -P "$runner" | head -1); else pid=$runner; fi
  window=$([[ -n $pid ]] && xdotool search --pid "$pid" 2>/dev/null | head -1)
  if [[ -n $window ]]; then
    xprop -id "$window" -f STEAM_GAME 32c -set STEAM_GAME 413091
    xdotool windowactivate "$window" 2>/dev/null
    sleep 0.5
    printf "window=%s\n" "$window" > "$out/focus.txt"
    echo "focused=$(xprop -root GAMESCOPE_FOCUSED_APP 2>/dev/null | sed -n 's/.*= //p')" >> "$out/focus.txt"
    break
  fi
  sleep 0.1
done
wait "$runner"
status=$?
[[ -n ${sampler:-} ]] && kill "$sampler" 2>/dev/null
wait "$watcher"
echo "status=$status" >> "$out/focus.txt"
cp "$out/data/ezfs/native.log" "$out/native.log" 2>/dev/null
echo "temperature=$(cat /sys/class/drm/card*/device/hwmon/hwmon*/temp1_input 2>/dev/null | head -1)" >> "$out/focus.txt"
exit "$status"
