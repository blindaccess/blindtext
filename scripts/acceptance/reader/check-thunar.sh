#!/bin/bash
# Move through the files of Thunar in its list with details, and require the name of each one:
# check-thunar.sh READER. It needs Xvfb, xfwm4, xfconf, xdotool and Thunar, and makes no sound.
set -u
reader=${1:?uso: check-thunar.sh LECTOR}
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
until [ -s "$folder/display" ]; do sleep 0.1; done
DISPLAY=:$(cat "$folder/display"); export DISPLAY
xfwm4 --compositor=off >/dev/null 2>&1 &
sleep 1
xfconf-query -c thunar -p /last-view -n -t string -s ThunarDetailsView
"$reader" >"$folder/reader.log" 2>&1 &
sleep 3
thunar "$folder/files" >/dev/null 2>&1 &
sleep 3
for _ in 1 2 3; do xdotool key Down; sleep 1.2; done
thunar -q >/dev/null 2>&1
kill $(jobs -p) 2>/dev/null
SESSION
timeout -k 5 60 bash "$root/scripts/audio-null.sh" -- bash "$folder/session.sh" "$folder" "$reader" \
    >"$folder/log" 2>&1
cut -f2- "$folder/said"
# The first row may come in the same phrase as the window.
for name in alfa beta 'nota\.txt'; do
    cut -f2- "$folder/said" | grep -qE "(^|\. )$name, " || { echo "Nobody said the row of $name."; exit 1; }
done
echo "Each row was said with its name."
