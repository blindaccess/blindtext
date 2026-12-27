#!/bin/bash
# Walk the menu of Cinnamon with arrows in a private X11 session, and print what the reader says.
# Usage, in the VM: check-cinnamon-menu.sh NEW_FOLDER READER_BINARY QUOTA_US GAP_SECONDS
# QUOTA_US is the processor of Cinnamon in each 100000 us. The result goes to the new folder.
# KEYS are the keys, EXT a folder with an extension and MENU one with another menu applet.
# It needs xvfb, xdotool and sudo without a password.
set -u
[ "$#" -ge 4 ] || { sed -n '2,7p' "$0"; exit 2; }
repository=$(cd "$(dirname -- "$0")/../../.." && pwd) || exit 1
# The result needs a folder of its own, which is never an old one.
case $1 in *$'\n'*) echo "The folder has a newline in its name."; exit 2 ;; esac
mkdir -- "$1" && output=$(cd -- "$1" && pwd) || exit 1
reader=$2; quota=$3; gap=$4
group=/sys/fs/cgroup/blindtext-slow-$$
sudo -n mkdir "$group" && trap 'sudo -n rmdir "$group" 2>/dev/null' EXIT || exit 1
echo "$quota 100000" | sudo -n tee "$group/cpu.max" >/dev/null || exit 1
cat >"$output/in.sh" <<SH || exit 1
O=$output G=$group READER=$reader GAP=$gap START=${START:-14} MENU=${MENU:-} EXT=${EXT:-}
KEYS="${KEYS:-Down Down Down Right Down Down Down Down Up Up Left Down Right Down Down Down}"
SH
cat >>"$output/in.sh" <<'SH'
export XDG_CONFIG_HOME=$O/config XDG_CACHE_HOME=$O/cache XDG_DATA_HOME=$O/data GSETTINGS_BACKEND=keyfile
export XDG_CURRENT_DESKTOP=X-Cinnamon DESKTOP_SESSION=cinnamon LIBGL_ALWAYS_SOFTWARE=1 LANG=es_AR.UTF-8
[ -z "$MENU" ] || { mkdir -p $O/data/cinnamon/applets; cp -r $MENU $O/data/cinnamon/applets/menu@cinnamon.org; }
unset WAYLAND_DISPLAY; export XDG_SESSION_TYPE=x11
exec 3<>$O/display; Xvfb -displayfd 3 -screen 0 1280x720x24 >/dev/null 2>&1 & x=$!
sleep 2; export DISPLAY=:$(cat $O/display)
wireplumber >/dev/null 2>&1 & w=$!
[ -z "$EXT" ] || { mkdir -p $O/data/cinnamon/extensions; cp -r $EXT $O/data/cinnamon/extensions/; gsettings set org.cinnamon enabled-extensions "['${EXT##*/}']"; }
gsettings set org.cinnamon.desktop.interface toolkit-accessibility true
gsettings set org.gnome.desktop.interface toolkit-accessibility true
for p in IsEnabled ScreenReaderEnabled; do gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.freedesktop.DBus.Properties.Set org.a11y.Status $p '<true>' >/dev/null; done
(p=$BASHPID; echo $p | sudo -n tee $G/cgroup.procs >/dev/null || exit 1; touch $O/slow; exec cinnamon >$O/cinnamon.log 2>&1) &
sleep $START
BLINDTEXT_REGISTRAR_DICHOS=$O/speech $READER --compatibilidad orca >$O/reader.log 2>&1 & r=$!
A=$(gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.a11y.Bus.GetAddress | cut -d"'" -f2)
dbus-monitor --address "$A" >$O/events.raw 2>/dev/null & m=$!
sleep 4
ev() { timeout 20 gdbus call --session --timeout 20 --dest org.Cinnamon --object-path /org/Cinnamon --method org.Cinnamon.Eval "$1"; }
ev "imports.ui.appletManager.getRunningInstancesForUuid('menu@cinnamon.org')[0].menu.open()"
sleep 4
for k in $KEYS; do echo "$(date +%s.%N) $k" >>$O/keys; xdotool key $k; sleep $GAP; done
sleep 4
kill $r; sleep 1; kill $m $w $x; pkill -g 0 -f cinnamon; sleep 1
SH
timeout -k 5 100 "$repository/scripts/audio-null.sh" -- bash "$output/in.sh" >"$output/log" 2>&1
status=$?
grep -E "^\((true|false)|Error" "$output/log" | cut -c1-200
[ -e "$output/slow" ] || { echo "Cinnamon was not slowed."; exit 1; }
grep -q "^(true" "$output/log" || { echo "The menu did not open."; exit 1; }
[ "$(wc -l <"$output/speech")" -ge 4 ] || { echo "The menu was silent."; exit 1; }
cat "$output/speech"
exit "$status"
