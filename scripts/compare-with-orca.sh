#!/bin/sh
# Compares what Orca presents with what blindtext says in the same run (f11.022). Linux only; uses
# the Orca installed in the prefix and its JSONL recorder.
#
# usage: scripts/compare-with-orca.sh --salida PREFIX [--binario PATH] [--orca PATH]
#        [--intervalo-ms MS] [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# Inside the private session of audio-null.sh it starts headless gnome, the virtual keyboard and the
# test GTK4 app, and runs the same run twice: first with Orca (Insert+Tab is not Orca's: its desktop
# profile uses KP_Enter for where am I, KP_Add to say all and Insert+Q to quit) and Orca's recorder
# (`output_recorder.py`, switched on by the test command `SetLogFileForTesting` of the service
# `org.gnome.Orca1.Service`), then with blindtext and `BLINDTEXT_REGISTRAR_DICHOS`. It leaves Orca's
# JSONL, blindtext's utterances, the steps of each run and the side-by-side report built by
# scripts/compare-steps.py.
#
# Files: PREFIX.orca.debug, .dichos, .recorrido-orca and .recorrido (the time of each step),
# .pasos-orca and .pasos (what the application did), .comparacion.txt and the .log files.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
output_result=
binary="$root/target/release/blindtext"
orca="$HOME/.local/opt/blindtext/bin/orca"
interval_ms=3500
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --orca) orca=$2; shift 2 ;;
    --intervalo-ms) interval_ms=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
[ -n "$output_result" ] || { echo "error: --salida PREFIX is missing" >&2; exit 2; }
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
[ -x "$orca" ] || { echo "error: orca is missing in $orca" >&2; exit 2; }
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")
orca=$(CDPATH='' cd -- "$(dirname -- "$orca")" && pwd)/$(basename -- "$orca")
mkdir -p "$(dirname -- "$output_result")" || exit 2
output_result=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd)/$(basename -- "$output_result")

if [ "$internal" -eq 0 ]; then
  PATH="$prefix_pipewire/bin:$PATH"
  LD_LIBRARY_PATH="$prefix_pipewire/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$prefix_pipewire/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$prefix_pipewire/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$prefix_pipewire/share/pipewire"
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  export LD_LIBRARY_PATH="$prefix_atspi/lib:$LD_LIBRARY_PATH"
  export XDG_DATA_DIRS="$prefix_atspi/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  # -o closes the lock's file descriptor before executing: no child (speech-dispatcher, orca)
  # inherits it and holds it when the script ends.
  exec flock -o "$HOME/verificar.cerrojo" "$directory_script/audio-null.sh" -- "$0" --interno \
    --salida "$output_result" --binario "$binary" --orca "$orca" --intervalo-ms "$interval_ms" \
    --prefijo-atspi "$prefix_atspi"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh.
groups=
clean_up() {
  trap '' HUP INT TERM
  for object_group in $groups; do
    /bin/kill -TERM -- "-$object_group" 2>/dev/null
  done
  sleep 1
  for object_group in $groups; do
    /bin/kill -KILL -- "-$object_group" 2>/dev/null
  done
}
trap clean_up 0
trap 'exit 143' HUP INT TERM

wait_file() { # wait_file ARCHIVO PATRON DECIMAS
  wait_period=0
  until grep -q "$2" "$1" 2>/dev/null; do
    [ "$wait_period" -lt "$3" ] || return 1
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
}

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null
# What an earlier run left would be taken for this one.
rm -f -- "$output_result.orca.debug" "$output_result.dichos" "$output_result.dichos.times" \
  "$output_result.recorrido-orca" "$output_result.recorrido" "$output_result.comparacion.txt" || exit 1

setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber did not set the default sink" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done

setsid gnome-shell --headless --wayland --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
wait_period=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$wait_period" -lt 200 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 60

fifo_keyboard="$XDG_RUNTIME_DIR/teclado.fifo"
mkfifo "$fifo_keyboard"
: >"$output_result.teclas"
export TECLADO_ORDENES="$fifo_keyboard" TECLADO_EVENTOS="$output_result.teclas"
stop_in_session pipewire-pulse
sleep 1
keyboard=""
attempt=1
while [ "$attempt" -le 4 ]; do
  rm -f "$XDG_RUNTIME_DIR/teclado-virtual.log"
  setsid python3 "$directory_script/gnome-virtual-keyboard.py" \
    >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
  keyboard=$!
  groups="$groups $keyboard"
  if wait_file "$XDG_RUNTIME_DIR/teclado-virtual.log" '^listo' 300; then
    break
  fi
  # The request to the portal can get stuck in a call that does not respond to TERM: it is killed.
  kill -TERM "$keyboard" 2>/dev/null
  sleep 1
  kill -KILL "$keyboard" 2>/dev/null
  wait "$keyboard" 2>/dev/null
  keyboard=""
  sleep 1
  attempt=$((attempt + 1))
done
[ -n "$keyboard" ] || {
  echo "error: the virtual keyboard could not be opened" >&2
  cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2
  exit 1
}

# Orca with the oracle in its own debug output: each announcement leaves a line `SPEECH OUTPUT:
# '<text>'`. The D-Bus recorder (`output_recorder.py`) is no use here: the test command that turns
# it on requires ORCA_TEST_RPC_SECRET and, with that secret, Orca 51.1 forces a test speech factory
# (`tests.integration_tests.harness.dummy_speech_server`) that is not installed, so it presents
# nothing. Without the secret it speaks through speech-dispatcher and the debug output logs it
# anyway.
#
# The startup of scripts/measure-external-focus.sh is replicated, which does make Orca present on
# this VM: a private speech-dispatcher with its own socket, and Orca with the prefix's libraries and
# modules, waiting for its greeting to open the audio stream in PipeWire.
configuration="$XDG_CONFIG_HOME/speech-dispatcher"
mkdir -p "$configuration" "$XDG_RUNTIME_DIR/speech-dispatcher"
cp /etc/speech-dispatcher/speechd.conf "$configuration/speechd.conf"
{
  echo
  echo '# --- overrides of scripts/compare-with-orca.sh'
  echo 'AudioOutputMethod "pipewire"'
  echo 'DefaultModule espeak-ng'
} >>"$configuration/speechd.conf"
setsid speech-dispatcher --run-daemon --communication-method unix_socket \
  --socket-path "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" \
  --config-dir "$configuration" --log-level 3 --log-dir "$XDG_RUNTIME_DIR/spd-log" --timeout 0 \
  >"$XDG_RUNTIME_DIR/speech-dispatcher.out" 2>&1 &
groups="$groups $!"
wait_period=0
until [ -S "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" ]; do
  [ "$wait_period" -lt 100 ] || { echo "error: speech-dispatcher did not open its socket" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
# The daemon's pid is taken from the socket: `$!` is the process setsid launched, and the daemon may
# end up with another pid. So it is killed at the end by the one actually listening. fuser prints
# "path: pid...": the first pid after the colon is taken, and it waits for it to appear because the
# socket file may exist an instant before the bind.
pid_speechd=
wait_period=0
until [ -n "$pid_speechd" ]; do
  pid_speechd=$(fuser "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" 2>/dev/null | sed 's/.*: *//' | awk '{print $1}')
  [ -n "$pid_speechd" ] && break
  [ "$wait_period" -lt 100 ] || { echo "error: the pid of speech-dispatcher could not be found" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
groups="$groups $pid_speechd"
# Keys without modifier from the desktop profile (KP_Add, KP_Enter) do not get capture in this
# session: the a11y returns id 0 and Orca's commands never run. It switches to the laptop layout
# with Insert as the modifier (say all Insert+semicolon, where am I Insert+Enter), only in the run's
# private dconf; the account's settings are not touched. The path includes the profile:
# /org/gnome/orca/<profile>/<schema>/key, with the profile "default". The `dconf` command is not
# installed on the VM, so `gsettings` is used with the prefix's schema.
GSETTINGS_SCHEMA_DIR="$prefix_atspi/share/glib-2.0/schemas" \
  gsettings set org.gnome.Orca.Keybindings:/org/gnome/orca/default/keybindings/ \
  keyboard-layout laptop 2>/dev/null
GSETTINGS_SCHEMA_DIR="$prefix_atspi/share/glib-2.0/schemas" \
  gsettings set org.gnome.Orca.Keybindings:/org/gnome/orca/default/keybindings/ \
  laptop-modifier-keys "['Insert']" 2>/dev/null
pythonpaths=$(find "$prefix_atspi/lib" -type d \( -name site-packages -o -name dist-packages \) -print | paste -sd:)
setsid env GI_TYPELIB_PATH="$prefix_atspi/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}" \
  PYTHONPATH="$pythonpaths${PYTHONPATH:+:$PYTHONPATH}" \
  python3 "$orca" --debug-file="$output_result.orca.debug" >"$output_result.orca.log" 2>&1 &
the_orca=$!
groups="$groups $the_orca"
wait_period=0
until pw-cli ls Node 2>/dev/null | grep -q 'media.class = "Stream/Output/Audio"'; do
  kill -0 "$the_orca" 2>/dev/null || { echo "error: orca ended when it started" >&2; cat "$output_result.orca.log" >&2; exit 1; }
  [ "$wait_period" -lt 300 ] || { echo "error: orca was not ready in 30 seconds" >&2; cat "$output_result.orca.log" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
sleep 6

# The test app
: >"$output_result.pasos-orca"
PASO_ARCHIVO="$output_result.pasos-orca" ESCENARIO=texto setsid \
  python3 "$directory_script/test-application-gtk.py" 4 300 >"$output_result.app.log" 2>&1 &
application_layer=$!
groups="$groups $application_layer"
wait_file "$output_result.pasos-orca" 'texto-ventana' 200 || { echo "error: the application did not open" >&2; exit 1; }
: >"$output_result.pasos-orca"
sleep 1
kill -USR1 "$keyboard" 2>/dev/null
sleep 1
python3 "$directory_script/drive-text.py" "$fifo_keyboard" "$output_result.recorrido-orca" \
  --modo atajos-orca --intervalo-ms "$interval_ms" --lector-pid "$the_orca" || { echo "error: the path with orca failed" >&2; exit 1; }
sleep 2
# Orca notes the hour of the day, and the steps the monotonic clock.
clock_ns=$(python3 -c 'import time; print(time.time_ns() - time.monotonic_ns())') || exit 1
# Orca does not die to TERM on the first try: it is killed so as not to wait for it.
end_child "$the_orca" 10
orca_status=$?
# It was asked to end with its key and with a signal. Any other end is a failure of its own.
case "$orca_status" in
  0 | 137 | 143) ;;
  *) echo "error: orca ended with $orca_status" >&2; cat "$output_result.orca.log" >&2; exit 1 ;;
esac
end_child "$application_layer" 10
sleep 1

# blindtext with the record of what was said.
: >"$output_result.pasos"
PASO_ARCHIVO="$output_result.pasos" ESCENARIO=texto setsid \
  python3 "$directory_script/test-application-gtk.py" 4 300 >"$output_result.app2.log" 2>&1 &
application2=$!
groups="$groups $application2"
wait_file "$output_result.pasos" 'texto-ventana' 200 || { echo "error: the application did not open again" >&2; exit 1; }
BLINDTEXT_REGISTRAR_DICHOS="$output_result.dichos" setsid "$binary" >"$output_result.blindtext.log" 2>&1 &
screen_reader=$!
groups="$groups $screen_reader"
sleep 1.5
kill -USR1 "$keyboard" 2>/dev/null
sleep 1
python3 "$directory_script/drive-text.py" "$fifo_keyboard" "$output_result.recorrido" \
  --modo atajos --intervalo-ms "$interval_ms" || { echo "error: the path with blindtext failed" >&2; exit 1; }
sleep 2
# What was said is written on close: without a complete close there is nothing to compare with.
end_child "$screen_reader" 100 || { echo "error: blindtext did not close well" >&2; cat "$output_result.blindtext.log" >&2; exit 1; }
end_child "$application2" 10
# This run's speech-dispatcher is killed by pid: if it survives, it keeps the socket and whatever it
# inherited, even though the lock is no longer inherited by anyone.
kill -TERM "$pid_speechd" 2>/dev/null
sleep 1
kill -KILL "$pid_speechd" 2>/dev/null
wait "$pid_speechd" 2>/dev/null

python3 "$directory_script/compare-steps.py" --orca-debug "$output_result.orca.debug" \
  --pasos-orca "$output_result.recorrido-orca" --reloj-ns "$clock_ns" \
  --dichos "$output_result.dichos" --pasos "$output_result.recorrido" --salida "$output_result.comparacion.txt" || exit 1
cat "$output_result.comparacion.txt"
echo "done: raw output in $output_result.orca.debug and $output_result.dichos; report in $output_result.comparacion.txt"
