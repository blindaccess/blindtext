#!/usr/bin/env bash
# Type, delete and read the line in a terminal of VTE, as the ones of GNOME and Linux Mint.
# Usage: check-typing.sh <repository> <new output folder> [insert|caps] [echo] [key...]
# It needs gir1.2-vte-2.91.
# The keys are keysyms, and a plus joins a modifier: ffe3+6c is Ctrl+L. A word after = is typed fast.
# The page is served on a free port, written PORT here: =paseo.localhost:PORT ff0d visits it by name,
# and the history completes that address later.
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BAR_BROWSER=terminal
profile=${3:-insert}
export BAR_ECHO=${4:-}
export BAR_KEYS=${*:5}
export BAR_OUTPUT=$output
BAR_PORT=0
export BAR_PORT
export BLINDTEXT_PREFIJO_ATSPI=/usr
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/$BAR_BROWSER.speech"
export READER=${READER:-$code/target/debug/blindtext}

# Use the scripts of the project with this browser and these keys.
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/reader" <<'SH'
#!/bin/bash
export XDG_CONFIG_HOME=${XDG_CONFIG_HOME:-$XDG_RUNTIME_DIR/config}
[ "${1:-}" = config ] || [ -z "$BAR_ECHO" ] || "$READER" config poner eco "$BAR_ECHO" >&2
exec "$READER" "$@"
SH
chmod +x "$lab/reader"
cat >"$lab/test-application-gtk.py" <<'PY'
import os
from pathlib import Path
import subprocess
import time

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Vte", "2.91")
from gi.repository import GLib, Gtk, Vte

# Keep every object event of the accessibility bus.
address = subprocess.check_output(
    ["gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
     "--method", "org.a11y.Bus.GetAddress"], encoding="utf-8").split("'")[1]
with (Path(os.environ["BAR_OUTPUT"]) / "events.raw").open("w", encoding="utf-8") as raw:
    subprocess.Popen(["dbus-monitor", "--address", address, "type='signal',interface='org.a11y.atspi.Event.Object'"],
                     stdout=raw)
window, terminal = Gtk.Window(title="Terminal"), Vte.Terminal()
shell = ["/bin/bash", "--norc", "--noprofile"]
terminal.spawn_sync(Vte.PtyFlags.DEFAULT, "/tmp", shell, ["PS1=listo$ ", "TERM=xterm-256color", "PATH=/usr/bin:/bin"],
                    GLib.SpawnFlags.DEFAULT, None, None, None)
window.add(terminal)
window.connect("destroy", Gtk.main_quit)
window.show_all()
terminal.grab_focus()
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
Gtk.main()
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Go to the address bar, write in it, delete, move and accept.
def steps(fifo, _steps_file, _interval_ms):
    usual = "ffe3+6c 69 64 65 6e ff08 6e 74 69 2e ff51 ff50 ff57 ff54 ff52 ff1b"
    driver.wait_until_ready(9000)
    with (Path(os.environ["BAR_OUTPUT"]) / "keys").open("w", encoding="utf-8") as journal:
        for key in (os.environ["BAR_KEYS"] or usual).replace("PORT", os.environ["BAR_PORT"]).split():
            print(f"{time.time():.4f} {key}", file=journal, flush=True)
            if key.startswith("="):
                for letter in key[1:]:
                    driver.transmit_message(fifo, f"tecla {ord(letter):x}")
                    driver.wait_until_ready(120)
                driver.wait_until_ready(800)
                continue
            *modifiers, symbol = key.split("+")
            for modifier in modifiers:
                driver.transmit_message(fifo, f"pulsar {modifier}")
            driver.transmit_message(fifo, f"tecla {symbol}")
            for modifier in modifiers:
                driver.transmit_message(fifo, f"soltar {modifier}")
            driver.wait_until_ready(1500)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY

timeout -k 10s 170s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "$lab/reader" --salida "$lab/bar" >"$lab/bar.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -3 "$lab/bar.log"; exit "$measured"; }

# Put each event of the text or the focus after the key that caused it.
python3 - "$output" <<'PY'
from pathlib import Path
import re
import sys

output = Path(sys.argv[1])
keys = [line.split() for line in (output / "keys").read_text().splitlines()]
lines = [(float(hour), f"== key {key}") for hour, key in keys]
start = keys[0]
for block in re.split(r"(?m)^(?=signal )", (output / "events.raw").read_text(errors="replace")):
    head = re.match(r"signal time=(\S+) sender=(\S+) .*path=(\S+); interface=\S+\.(\w+); member=(\w+)", block)
    if not head or float(head[1]) < float(start[0]) - 1:
        continue
    fields = re.findall(r'^   (?:variant\s+)?(?:string|int32|uint32|boolean) (.*)$', block, re.M)
    lines.append((float(head[1]), f"{head[2]}{head[3].replace('/org/a11y/atspi', '')} {head[5]} {' '.join(fields[:4])}"))
text = "\n".join(f"{hour - float(start[0]):8.3f} {what}" for hour, what in sorted(lines, key=lambda line: line[0]))
(output / "events.txt").write_text(text + "\n")
PY
cat "$BLINDTEXT_REGISTRAR_DICHOS"
