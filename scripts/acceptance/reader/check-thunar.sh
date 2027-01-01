#!/bin/bash
# Move through the files of Thunar in its list with details, and require the name of each one:
# check-thunar.sh READER. It needs Xvfb, xfwm4, xfconf, xdotool and Thunar, and makes no sound.
set -u
reader=${1:?usage: check-thunar.sh READER}
root=$(cd "$(dirname "$0")/../../.." && pwd) || exit 1
folder=$(mktemp -d /tmp/blindtext-thunar.XXXXXX) || exit 1
trap 'rm -rf -- "${folder:?}"' EXIT
mkdir -p "$folder/files/alfa" "$folder/files/beta" && echo x >"$folder/files/nota.txt" || exit 1

cat >"$folder/session.sh" <<'SESSION'
folder=$1 reader=$2
unset WAYLAND_DISPLAY
export GDK_BACKEND=x11 HOME=$folder BLINDTEXT_REGISTRAR_DICHOS=$folder/said
gsettings set org.gnome.desktop.interface toolkit-accessibility true
Xvfb -displayfd 5 -screen 0 1000x700x24 5>"$folder/display" >/dev/null 2>&1 &
for _ in $(seq 100); do [ ! -s "$folder/display" ] || break; sleep 0.1; done
[ -s "$folder/display" ] || { echo "error: Xvfb did not start" >&2; exit 1; }
DISPLAY=:$(cat "$folder/display"); export DISPLAY
xfwm4 --compositor=off >/dev/null 2>&1 &
sleep 1
# Write down when each step begins, in the clock of what the reader says.
step() { python3 -c 'import sys, time; print(time.monotonic_ns(), sys.argv[1])' "$1" >>"$folder/session.pasos"; }
xfconf-query -c thunar -p /last-view -n -t string -s ThunarDetailsView || exit 1
"$reader" >"$folder/reader.log" 2>&1 &
reader_pid=$!
sleep 3
step open
thunar "$folder/files" >/dev/null 2>&1 &
sleep 4
for name in first second third; do
    step "$name"
    xdotool key Down || exit 1
    sleep 1.5
done
step close
thunar -q >/dev/null 2>&1
# what was said is written at the end of the reader
kill -TERM "$reader_pid" || { echo "error: the reader was not there any more" >&2; exit 1; }
for _ in $(seq 100); do kill -0 "$reader_pid" 2>/dev/null || break; sleep 0.1; done
! kill -0 "$reader_pid" 2>/dev/null || { echo "error: the reader did not end" >&2; exit 1; }
wait "$reader_pid"
echo $? >"$folder/session.estado"
: >"$folder/session.tramos"
kill $(jobs -p) 2>/dev/null
exit 0
SESSION
timeout -k 5 90 bash "$root/scripts/audio-null.sh" -- bash "$folder/session.sh" "$folder" "$reader" \
    >"$folder/log" 2>&1
status=$?
[ "$status" -eq 0 ] || { echo "The session ended with $status."; tail -n 5 "$folder/log"; exit 1; }
cut -f2- "$folder/said"
python3 -I "$root/scripts/acceptance/lib/judge.py" thunar-rows "$folder/said" "$folder/session"
