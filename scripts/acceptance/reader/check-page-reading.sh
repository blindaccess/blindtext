#!/usr/bin/env bash
# Load a page that is longer than the window and keep what the reader says of it by itself, or what
# it answers to some keys, given as keysyms: FF7F FF54 FF54 is Num Lock and Down twice, and a plus
# joins a modifier, as in FFE1+FF50 for Shift+Home.
# Usage: check-page-reading.sh <repository> <new output folder> [firefox|chromium] [key...]
# PAGE_BODY=long-line changes the page for one with a line of 3,000 characters without breaks, and
# PAGE_BODY=FILE for the HTML of that file. PAGE_BODY=editor has an editable text with the focus.
# With CLIPBOARD=1 the session has GPaste, so the reader can say what was copied.
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export LIVE_BROWSER=${3:-firefox}
export PAGE_KEYS=${*:4}
export BLINDTEXT_SCRIPTS="$code/scripts"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"
export LIVE_REGION_PAGE="$output/page.html"
export BLINDTEXT_REGISTRAR_DICHOS="$output/$LIVE_BROWSER.speech"
export READER=${READER:-$code/target/debug/blindtext}

# Sixty short paragraphs, far more than the window shows.
{
    echo '<!DOCTYPE html><html lang="es"><meta charset="utf-8"><title>Lista larga</title><body>'
    if [ "${PAGE_BODY:-}" = long-line ]; then
        echo '<p>Antes.</p><pre>'
        seq -f 'dato%g' 400 | tr '\n' ' '
        printf '\nsegundo renglón\n'
        head -c 1500 /dev/zero | tr '\0' 'x'
        echo '</pre><p>Después.</p>'
    elif [ "${PAGE_BODY:-}" = editor ]; then
        echo '<div id="note" contenteditable="true" aria-label="Mensaje"><p><br></p></div>'
        echo '<script>onload = () => document.getElementById("note").focus();</script>'
    elif [ -n "${PAGE_BODY:-}" ]; then
        cat "$PAGE_BODY"
    else
        for number in $(seq 60); do echo "<p style=\"margin:2em\">Renglón $number.</p>"; done
    fi
    echo '</body></html>'
} >"$LIVE_REGION_PAGE"

# Start the reader with the preference on, and only wait.
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
# GPaste needs the bridge to X11 of the desktop, and a profile of its own.
if [ -n "${CLIPBOARD:-}" ]; then
    rm "$lab/measure-text.sh"
    python3 -I - "$code/scripts/measure-text.sh" "$lab/measure-text.sh" <<'PY'
from pathlib import Path
import sys

source, copy = map(Path, sys.argv[1:])
text = source.read_text()
PROFILE = '''for kind in CONFIG CACHE DATA; do
  export "XDG_${kind}_HOME=$XDG_RUNTIME_DIR/$kind"
  mkdir -m 700 -p "$XDG_RUNTIME_DIR/$kind"
done
dbus-update-activation-environment XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME
'''
GPASTE = '''# The sound of the desktop asks its own bridge to X11, and sometimes before that bridge is ready. Then
# each one waits for the other for ever, and the check has to be run again.
if ! gdbus call --session --timeout 3 --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.freedesktop.DBus.Properties.Get org.gnome.Shell ShellVersion >/dev/null 2>&1; then
  echo "the desktop is stuck with its bridge to X11: run it again" >&2
  exit 1
fi
bridge=$(sed -n 's/.*public X11 display \\(:[0-9]*\\).*/\\1/p' "$XDG_RUNTIME_DIR/gnome-shell.log")
cookie=$(find "$XDG_RUNTIME_DIR" -maxdepth 3 -name '.mutter-Xwaylandauth.*' -print -quit)
DISPLAY="$bridge" XAUTHORITY="$cookie" GDK_BACKEND=x11 setsid /usr/libexec/gpaste/gpaste-daemon >"$XDG_RUNTIME_DIR/gpaste.log" 2>&1 &
groups="$groups $!"
sleep 2
gdbus call --session --timeout 4 --dest org.gnome.GPaste --object-path /org/gnome/GPaste --method org.gnome.GPaste2.Track true || exit 1
'''
for old, new in (
    ("export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland\n", PROFILE + "export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland\n"),
    ("setsid gnome-shell --headless --wayland --no-x11", "setsid gnome-shell --headless --wayland"),
    ("export WAYLAND_DISPLAY=wayland-0\nsleep 6\n", "export WAYLAND_DISPLAY=wayland-0\nsleep 6\n" + GPASTE),
):
    assert text.count(old) == 1, old
    text = text.replace(old, new)
copy.write_text(text)
copy.chmod(0o755)
PY
fi
cat >"$lab/reader" <<'SH'
#!/bin/bash
export XDG_CONFIG_HOME=${XDG_CONFIG_HOME:-$XDG_RUNTIME_DIR/config}
[ "${1:-}" = config ] || [ -n "$PAGE_KEYS" ] || "$READER" config poner say-all-on-page-load si >&2
exec "$READER" "$@"
SH
chmod +x "$lab/reader"
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Press the keys, or load the page again with F5 and let it be read. Close the reader at the end.
def steps(fifo, steps_file, _interval_ms):
    keys = os.environ["PAGE_KEYS"].split()
    driver.wait_until_ready(11000)
    for key in keys or ["FFC2"]:
        driver.note(steps_file, "keys" if keys else "reload")
        *modifiers, last = key.split("+")
        for modifier in modifiers:
            driver.transmit_message(fifo, f"pulsar {modifier}")
        driver.transmit_message(fifo, f"tecla {last}")
        for modifier in modifiers:
            driver.transmit_message(fifo, f"soltar {modifier}")
        driver.wait_until_ready(1800)
    driver.wait_until_ready(1000 if keys else 95000)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY

timeout -k 10s 170s "$lab/measure-text.sh" --modo pasos --tecla-lector insert \
    --binario "$lab/reader" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -3 "$lab/live.log"; exit "$measured"; }
cat "$BLINDTEXT_REGISTRAR_DICHOS"
[ -n "$PAGE_KEYS" ] || python3 -I "$code/scripts/acceptance/lib/judge.py" page-reading "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
