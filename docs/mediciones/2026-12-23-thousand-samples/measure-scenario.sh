#!/usr/bin/env bash
# Time one f01 scenario many times: measure-scenario.sh CHECKOUT OUTPUT BINARY SCENARIO COUNT [VOICE]
set -euo pipefail
code=$(cd "$1" && pwd); output=$(cd "$2" && pwd); binary=$3
export REPEAT_SCENARIO=$4 REPEAT_COUNT=$5; voice=${6:-espeak}
here=$(cd "$(dirname "$0")" && pwd)
# VS Code opens a socket 77 characters below this folder, and the limit is 103.
[ "$REPEAT_SCENARIO" != editor ] || [ ${#output} -le 26 ] || { echo "The output path must have at most 26 characters" >&2; exit 2; }
fixtures="$code/docs/reanudacion/2026-12-13/latency-scenarios"
case "$REPEAT_SCENARIO" in
    firefox|chromium|editor) fixture=navigation-application.py; export BASELINE_NAVIGATION=$REPEAT_SCENARIO ;;
    terminal|window|idle|table) fixture=desktop-application.py; export BASELINE_DESKTOP=$REPEAT_SCENARIO ;;
    list) fixtures=$here; fixture=list-application.py ;;
    *) exit 2 ;;
esac

# A new Firefox profile leaves 3.8 MB in the temporary folder, which is memory in Debian.
export TMPDIR="$output/tmp"; mkdir "$TMPDIR"
trap 'rm -rf "$TMPDIR"' EXIT

# Replace the driver and the application of the text harness.
lab="$output/lab"; mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in drive-text.py|test-application-gtk.py) ;; *) ln -s "$source" "$lab/" ;; esac
done
ln -s "$fixtures/$fixture" "$lab/test-application-gtk.py"
ln -s "$here/repeat-key.py" "$lab/drive-text.py"
export BLINDTEXT_SCRIPTS="$code/scripts" BLINDTEXT_REGISTRAR_DICHOS="$output/series.speech"
export LIVE_REGION_BROWSER="$code/docs/reanudacion/2026-12-12/regiones-vivas/live-region-browser.py"

# Let the isolated reader find the installed voice, and prove that it loaded it.
if [ "$voice" != espeak ]; then
    printf '#!/bin/sh\nexport XDG_DATA_HOME="$HOME/.local/share"\nexec "%s" "$@"\n' "$binary" >"$lab/reader"
    chmod +x "$lab/reader"; binary="$lab/reader"
    (for _ in $(seq 1 300); do
        grep -qs onnxruntime "/proc/$(pgrep -nx hilo_nucleo)/maps" && echo "$voice" >"$output/voice-loaded" && break
        sleep 0.2
    done) &
fi
"$lab/measure-text.sh" --modo pasos --binario "$binary" --voz "$voice" --salida "$output/series" >"$output/series.log" 2>&1
grep -Fxq 0 "$output/series.estado"
[ "$voice" = espeak ] || grep -qx "$voice" "$output/voice-loaded"
rm -rf "$output/series.pcm" "$lab"
python3 "$here/summarize.py" "$output"
