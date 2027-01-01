#!/usr/bin/env bash
# Take away from the reader its session bus for eight seconds, or stop the thread of Daniela, or let
# an Orca come and go in the middle of a burst of copies. In the case "first" that Orca is already
# there when the reader starts, without the keyboard, and the reader has to stay quiet.
# Usage: check-lost-parts.sh <repository> <new output folder> bus|voice|orca|first
# It runs in the VM. The voice case stops one thread with ptrace, so it asks for sudo.
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export LOST_PART=$3 LOST_LOG="$output/lost.log"
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/lost.speech"
export READER_BINARY="${READER:-$code/target/debug/blindtext}"
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

# The reader reaches the bus through a relay that can be cut, and says how it ends.
cat >"$lab/reader" <<'SH'
#!/bin/bash
if [ "${1:-}" = config ]; then exec "$READER_BINARY" "$@"; fi
mkdir -p "$XDG_DATA_HOME/blindtext"
ln -sfn "$HOME/.local/share/blindtext/voces" "$XDG_DATA_HOME/blindtext/voces"
if [ "$LOST_PART" = bus ]; then
    path=${DBUS_SESSION_BUS_ADDRESS#*path=}
    echo "${path%%,*}" >"$LOST_LOG.bus"
    # it belongs to the group of the reader, which the bench ends whatever happens
    socat "UNIX-LISTEN:$XDG_RUNTIME_DIR/relay,fork" "UNIX-CONNECT:${path%%,*}" &
    until [ -S "$XDG_RUNTIME_DIR/relay" ]; do sleep 0.05; done
    export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/relay"
fi
if [ "$LOST_PART" = first ]; then
    python3 "$(dirname "$0")/orca.py" >>"$LOST_LOG" &
    until grep -q there "$LOST_LOG" 2>/dev/null; do sleep 0.05; done
fi
"$READER_BINARY" "$@" &
echo $! >"$LOST_LOG.pid"
status=0
wait $! || status=$?
echo "$(date +%s) reader ended with $status" >>"$LOST_LOG"
exit $status
SH
chmod +x "$lab/reader"
cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

window = Gtk.Window(title="Notas")
window.add(Gtk.Entry())
window.connect("destroy", Gtk.main_quit)
window.show_all()
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    steps.write(f"{time.monotonic_ns()} texto-ventana\n")
Gtk.main()
PY
cat >"$lab/freeze.py" <<'PY'
"""Stop one thread and keep it stopped: freeze.py TID SECONDS."""
import ctypes
import os
import sys
import time

libc = ctypes.CDLL(None, use_errno=True)
PTRACE_ATTACH = 16
thread, seconds = int(sys.argv[1]), float(sys.argv[2])
if libc.ptrace(PTRACE_ATTACH, thread, None, None) != 0:
    raise SystemExit(os.strerror(ctypes.get_errno()))
WALL = 0x40000000
os.waitpid(thread, WALL)
print("stopped", flush=True)
# The process cannot end until this one collects the thread that it traces.
limit = time.monotonic() + seconds
while time.monotonic() < limit and os.waitpid(thread, WALL | os.WNOHANG)[0] == 0:
    time.sleep(0.1)
PY
cat >"$lab/orca.py" <<'PY'
"""Take the two names of Orca, and leave them one after the other behind a burst of copies."""
import os
import time
from pathlib import Path

from gi.repository import Gio, GLib

NAMES = ("org.gnome.Orca.Service", "org.gnome.Orca1.Service")
bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def call(method, kind, *values):
    path, name = "/org/freedesktop/DBus", "org.freedesktop.DBus"
    bus.call_sync(name, path, name, method, GLib.Variant(kind, values), None, 0, -1, None)


for name in (*NAMES, "org.gnome.GPaste"):
    call("RequestName", "(su)", name, 4)
print(f"{int(time.time())} Orca is there", flush=True)
if os.environ["LOST_PART"] == "orca":
    time.sleep(3)
else:
    # the reader is used beside Orca before it leaves, however slow the computer is
    release = Path(os.environ["LOST_LOG"] + ".release")
    limit = time.monotonic() + 90
    while not release.exists() and time.monotonic() < limit:
        time.sleep(0.05)
for name in NAMES:
    copy = GLib.Variant("(sst)", ("REPLACE", "HISTORY", 0))
    for _ in range(400):
        bus.emit_signal(None, "/org/gnome/GPaste", "org.gnome.GPaste2", "Update", copy)
    released = time.monotonic_ns()
    call("ReleaseName", "(s)", name)
    print(f"{int(time.time())} {name} left at {released}", flush=True)
    time.sleep(2)
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")
log = Path(os.environ["LOST_LOG"])
STEPS = []


# Leave a line in the log with the hour of each step.
def note(text):
    with log.open("a", encoding="utf-8") as file:
        file.write(f"{int(time.time())} {text}\n")
    if STEPS:
        driver.note(STEPS[0], text.replace(" ", "-"))


# Ask the reader over the real bus to say something.
def present(text):
    bus = "unix:path=" + Path(f"{log}.bus").read_text().strip()
    note(f"ask {text}")
    outcome = subprocess.run(["busctl", f"--address={bus}", "call", "ar.blindtext.Reader",
                              "/ar/blindtext/Reader/Speech", "ar.blindtext.Reader.Speech",
                              "PresentMessage", "s", text], capture_output=True, encoding="utf-8")
    driver.wait_until_ready(700)
    note(f"present {text}: {(outcome.stdout + outcome.stderr).strip()}")
    if outcome.stdout.strip() != "b true":
        raise SystemExit(f"the reader did not accept «{text}»")


# Type a letter, and ask where the focus is with a key of the reader.
def use(fifo, letter):
    note(f"use {letter}")
    driver.transmit_message(fifo, f"tecla {ord(letter):X}")
    driver.wait_until_ready(1200)
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(2500)


# Cut the relay, use the reader without the bus, and bring the relay back.
def lose_bus(fifo):
    present("antes")
    use(fifo, "a")
    subprocess.run(["pkill", "-f", f"UNIX-LISTEN:{os.environ['XDG_RUNTIME_DIR']}/relay"], check=True)
    note("bus lost")
    driver.wait_until_ready(1000)
    use(fifo, "b")
    driver.wait_until_ready(3300)
    relay = Path(os.environ["XDG_RUNTIME_DIR"]) / "relay"
    relay.unlink(missing_ok=True)
    real = Path(f"{log}.bus").read_text().strip()
    second = subprocess.Popen(["socat", f"UNIX-LISTEN:{relay},fork", f"UNIX-CONNECT:{real}"])
    try:
        note("bus back")
        driver.wait_until_ready(33000)
        present("después")
        driver.wait_until_ready(1500)
        use(fifo, "c")
        driver.with_reader(fifo, driver.KEY_Q)
        driver.wait_until_ready(2000)
    finally:
        second.terminate()


# Stop the thread that speaks, ask for a phrase, and wait for the reader to notice.
def stop_voice(fifo):
    use(fifo, "a")
    reader = int(Path(f"{log}.pid").read_text())
    threads = [task for task in Path(f"/proc/{reader}/task").iterdir()
               if (task / "comm").read_text().strip() == "hilo_piper"]
    helper = Path(__file__).with_name("freeze.py")
    subprocess.Popen(["sudo", "-n", "/usr/bin/python3", "-I", str(helper), threads[0].name, "60"],
                     stdout=log.open("a"), stderr=subprocess.STDOUT)
    for _ in range(100):
        driver.wait_until_ready(100)
        if "stopped\n" in log.read_text():
            break
    else:
        raise SystemExit("the thread of the voice was not stopped")
    note("without voice")
    driver.with_reader(fifo, driver.TABULATOR)
    for _ in range(50):
        driver.wait_until_ready(1000)
        if "reader ended" in log.read_text():
            return
    note("the reader never ended")
    os.kill(reader, signal.SIGKILL)
    raise SystemExit("the reader did not notice that it has no voice")


# Let Orca come and go, and use the reader when nobody else speaks.
def follow_orca(fifo):
    use(fifo, "a")
    helper = Path(__file__).with_name("orca.py")
    subprocess.run([sys.executable, str(helper)], stdout=log.open("a"), check=True)
    driver.wait_until_ready(1500)
    use(fifo, "b")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(2000)


# Use the reader while an Orca is there from the beginning, and after it leaves.
def follow_first_orca(fifo):
    note("the reader is used beside Orca")
    use(fifo, "a")
    if " left at " in log.read_text():
        raise SystemExit("Orca left before the reader was used beside it")
    Path(f"{log}.release").touch()
    while not (left := re.search(r"Orca1\.Service left at (\d+)", log.read_text())):
        driver.wait_until_ready(100)
    # the step has the time at which the last name was released, and not the one of this look
    with open(STEPS[0], "a", encoding="utf-8") as steps_file:
        steps_file.write(f"{left[1]} orca-left\n")
    driver.wait_until_ready(1500)
    note("the reader is used alone")
    use(fifo, "b")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(2000)


# Do what the check asks for.
def steps(fifo, steps_file, _interval_ms):
    STEPS.append(steps_file)
    driver.wait_until_ready(6000)
    {"bus": lose_bus, "voice": stop_voice, "orca": follow_orca,
     "first": follow_first_orca}[os.environ["LOST_PART"]](fifo)


driver.steps = steps
raise SystemExit(driver.main())
PY
voice=espeak
[ "$LOST_PART" != voice ] || voice=daniela
timeout -k 10s 170s "$lab/measure-text.sh" --modo pasos --tecla-lector insert --voz "$voice" \
    --binario "$lab/reader" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -n 3 "$lab/live.log"; exit "$measured"; }
cat "$LOST_LOG"
tail -n 5 "$lab/live.interno"
# The reader without a voice ends by itself, and leaves nothing to judge.
case $LOST_PART in
    voice)
        [ ! -s "$BLINDTEXT_REGISTRAR_DICHOS" ] || cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS"
        # by itself, after the voice was stopped, and with an error for the service to start it again
        awk '/without voice$/ { stopped = 1 } /reader ended with [1-9]/ && stopped { ended = 1 }
            /never ended/ { ended = 0; exit } END { exit !ended }' "$LOST_LOG"
        exit
        ;;
    bus) judged=lost-bus ;;
    orca) judged=orca-leaves ;;
    first) judged=orca-first ;;
esac
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" "$judged" "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
