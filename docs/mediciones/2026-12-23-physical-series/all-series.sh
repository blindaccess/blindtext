#!/bin/sh
# Run every scenario on the laptop as root, first with the user's voice and then with eSpeak.
user=$1 sink=$2 folder=$3
id=$(id -u "$user"); home=$(getent passwd "$user" | cut -d: -f6)
as_user() { runuser -u "$user" -- env XDG_RUNTIME_DIR="/run/user/$id" "$@"; }

# Restart the reader with one voice and keep what the previous one said.
use_voice() {
    as_user systemctl --user stop blindtext
    [ -s "/run/user/$id/speech" ] && mv "/run/user/$id/speech" "$folder/$2.speech"
    as_user sed -i "s/^voz = .*/voz = \"$1\"/" "$home/.config/blindtext/config.toml"
    as_user systemctl --user start blindtext
    sleep 5
}

# Note the memory of the reader.
memory() {
    pid=$(as_user systemctl --user show -p MainPID --value blindtext)
    echo "$1 $(date +%T) $(awk '/^Pss:/{print $2 " kB"}' "/proc/$pid/smaps_rollup")"
}

series() {
    for scenario in "$@"; do
        rm -rf "$folder/run-${scenario%%=*}"
        memory "before ${scenario%%=*}"
        python3 -B "$folder/series.py" "$user" "$sink" "$folder" "$scenario"
        memory "after ${scenario%%=*}"
        pkill -u "$user" -f "/navigation/(editor|firefox)"
    done
}

cd "$folder" || exit 1
modprobe uinput
use_voice rhvoice discard
series window=200 list=200 chromium=200 editor=200
mkdir -p mateo && mv ./*.csv mateo/
use_voice espeak mateo
series list=1024 echo=1024 cut=1024 terminal=1024 window=1024 firefox=1024 chromium=1024 editor=1024 table=300 idle=120
use_voice rhvoice espeak
echo FINISHED
