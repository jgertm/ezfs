#!/usr/bin/env bash
# Replays a window of a session record on the Deck (replay.py): a paced pass in a window for frame
# times, then, when stills, a clip or a video are asked for, a pass with no window for pictures.
# Arguments: program, record directory, from, to, then the program's other replay arguments.
# Each pass writes to out/<pass>/ beside the record. The installed game's files are not touched.
set -u
program=$1 record=$2 from=$3 to=$4
shift 4
here=$(cd "$(dirname "$0")" && pwd)
out=$(dirname "$record")/out
rm -rf "$out"
mkdir -p "$out/data" "$out/timing" "$out/pictures"
export DISPLAY=:0 XDG_RUNTIME_DIR=/run/user/$(id -u)
# Its own data: the log, the saved fidelity and the records are not the installed game's.
export XDG_DATA_HOME=$out/data
pictures=()
timing=()
while (($#)); do
  case $1 in
    --stills|--clip-every) pictures+=("$1" "$2"); shift 2;;
    --video) pictures+=("$1" "$out/pictures/$2"); shift 2;;
    --live) timing+=("$1" --frame-log "$out/timing/flight.csv"); shift;;
    *) timing+=("$1"); shift;;
  esac
done
python3 "$here/input_watch.py" 600 > "$out/input.txt" &
watcher=$!
timeout --foreground --signal=TERM --kill-after=5 600 \
  "$program" --replay "$record" --from "$from" --to "$to" --out "$out/timing" "${timing[@]}" \
  > "$out/timing/stdout.log" 2> "$out/timing/stderr.log" &
runner=$!
# Gamescope shows the window as a game's only with a game's property. The window is the program's,
# the child of timeout: its process id, not timeout's, finds it.
for _ in $(seq 1 200); do
  child=$(pgrep -P "$runner" | head -1)
  window=$([[ -n $child ]] && xdotool search --pid "$child" 2>/dev/null | head -1)
  if [[ -n $window ]]; then
    xprop -id "$window" -f STEAM_GAME 32c -set STEAM_GAME 413091
    xdotool windowactivate "$window" 2>/dev/null
    sleep 0.5
    echo "focused=$(xprop -root GAMESCOPE_FOCUSED_APP 2>/dev/null | sed -n 's/.*= //p')" > "$out/focus.txt"
    break
  fi
  sleep 0.1
done
wait "$runner"
status=$?
kill "$watcher" 2>/dev/null
echo "timing=$status" > "$out/status.txt"
cat "$out/focus.txt" >> "$out/status.txt" 2>/dev/null || echo "focused=none: no window found" >> "$out/status.txt"
if ((${#pictures[@]})); then
  timeout --signal=TERM --kill-after=5 900 \
    "$program" --headless --replay "$record" --from "$from" --to "$to" --out "$out/pictures" "${timing[@]}" "${pictures[@]}" \
    > "$out/pictures/stdout.log" 2> "$out/pictures/stderr.log"
  echo "pictures=$?" >> "$out/status.txt"
fi
cp "$out/data/ezfs/native.log" "$out/native.log" 2>/dev/null
echo "temperature=$(cat /sys/class/drm/card*/device/hwmon/hwmon*/temp1_input 2>/dev/null | head -1)" >> "$out/status.txt"
exit "$status"
