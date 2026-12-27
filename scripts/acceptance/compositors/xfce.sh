#!/bin/sh
# Only what the check needs: the layouts, the window and the reader.
dbus-update-activation-environment --systemd DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP
sh -c 'BLINDTEXT_REGISTRAR_DICHOS=/tmp/reader.speech blindtext 2>/tmp/reader.log' &
# Xfce sets its own layout while it starts, and the reader has to follow the next one.
sh -c 'sleep 6; setxkbmap -layout us,es -option grp:win_space_toggle; exec python3 /mnt/new/key-window.py /tmp/keys.log' &
exec xfce4-session
