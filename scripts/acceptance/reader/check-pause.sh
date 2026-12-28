#!/usr/bin/env bash
# Read a long note in a browser, silence it with Control and go on with another Control.
# Usage: check-pause.sh <repository> <new output folder> [chromium|firefox] [insert|caps] [echo] [key...]
# Try: ffe3 is Control, = alone waits, and ff50 ff63+ff54 = ffe3 = = ffe3 = = = = = = = = reads the note.
# The keys are keysyms, and a plus joins a modifier: ffe3+6c is Ctrl+L. A word after = is typed fast.
# The page is served on a free port, written PORT here: =paseo.localhost:PORT ff0d visits it by name,
# and the history completes that address later.
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BAR_BROWSER=${3:-chromium}
profile=${4:-insert}
export BAR_ECHO=${5:-}
export BAR_KEYS=${*:6}
export BAR_OUTPUT=$output
BAR_PORT=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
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
import sys
import time

page = """<!doctype html><html lang="es"><meta charset="utf-8"><title>Paseo</title><p>El primer parrafo cuenta que un perro muy grande corre por la plaza del barrio mientras la gente mira, toma mate y conversa tranquila al sol de la tarde.</p><p>El segundo parrafo dice que despues llego la lluvia y todos volvieron corriendo a sus casas con las reposeras al hombro.</p><p>El tercero termina la historia.</p>
<textarea autofocus aria-label="Nota">La primera oracion de la nota es bastante larga para que se pueda cortar por la mitad mientras suena. La segunda oracion viene despues y tambien es larga, asi se nota si se salta algo. La tercera termina.</textarea></html>"""
output = Path(os.environ["BAR_OUTPUT"])
site = output / "site"
site.mkdir()
(site / "index.html").write_text(page, encoding="utf-8")
subprocess.Popen([sys.executable, "-m", "http.server", os.environ["BAR_PORT"], "--bind", "127.0.0.1",
                  "--directory", str(site)])
profile = Path(os.environ["XDG_RUNTIME_DIR"]) / "bar-profile"
profile.mkdir()

# Keep every object event of the accessibility bus.
address = subprocess.check_output(
    ["gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
     "--method", "org.a11y.Bus.GetAddress"], encoding="utf-8").split("'")[1]
with (output / "events.raw").open("w", encoding="utf-8") as raw:
    signals = [f"type='signal',interface='org.a11y.atspi.Event.{kind}'" for kind in ("Object", "Window")]
    # BAR_CALLS=1 keeps also what the reader asks and when each answer comes
    subprocess.Popen(["dbus-monitor", "--address", address,
                      *([] if os.environ.get("BAR_CALLS") else signals)], stdout=raw)
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
location = f"http://127.0.0.1:{os.environ['BAR_PORT']}/"
if os.environ["BAR_BROWSER"] == "chromium":
    os.execvp("chromium", ["chromium", "--ozone-platform=wayland", "--disable-gpu", "--no-first-run",
                           "--no-default-browser-check", "--disable-background-networking",
                           f"--user-data-dir={profile}", location])
(profile / "user.js").write_text(
    'user_pref("app.update.auto", false);\n'
    'user_pref("datareporting.policy.dataSubmissionEnabled", false);\n'
    'user_pref("browser.aboutwelcome.enabled", false);\n'
    'user_pref("browser.startup.homepage_override.mstone", "ignore");\n', encoding="utf-8")
os.environ["MOZ_ENABLE_WAYLAND"] = "1"
os.execvp("firefox-esr", ["firefox-esr", "--no-remote", "--profile", str(profile), location])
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
def steps(fifo, steps_file, _interval_ms):
    usual = "ffe3+6c 69 64 65 6e ff08 6e 74 69 2e ff51 ff50 ff57 ff54 ff52 ff1b"
    driver.wait_until_ready(9000)
    with (Path(os.environ["BAR_OUTPUT"]) / "keys").open("w", encoding="utf-8") as journal:
        for key in (os.environ["BAR_KEYS"] or usual).replace("PORT", os.environ["BAR_PORT"]).split():
            print(f"{time.time():.4f} {key}", file=journal, flush=True)
            driver.note(steps_file, key)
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
# With the keys of checks.txt the second Control goes on to the end.
case " $BAR_KEYS " in
    *" ffe3 "*" ffe3 "*) python3 -I "$code/scripts/acceptance/lib/judge.py" pause "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/bar" ;;
esac
