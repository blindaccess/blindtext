#!/bin/sh
# measures the real reader's startup (f11.005): from exec to the first sample with signal on the
# null sink monitor, and from exec to the start of the «Lector activo.» greeting by correlation. It
# also leaves the names of the process's threads, read from /proc/PID/task/*/comm (f11.004). Linux
# only.
#
# usage: scripts/measure-reader-startup.sh --salida PREFIX [--binario PATH] [--repeticiones N]
#        [--espera-ms MS] [--senal TERM|INT] [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# per repetition, in a private session of scripts/audio-null.sh: wireplumber, headless gnome-shell,
# the sink monitor recorder and `blindtext` without subcommand. The monotonic time is recorded just
# before exec, it is left to run for --espera-ms, the thread names are read, the --senal signal is
# sent (SIGTERM by default; SIGINT with `--senal INT`), and the recorder is stopped. The reader's
# exit status is left in PREFIX-N.estado: with the signal it must exit 0 (clean close).
#
# files with the prefix and the repetition number: PREFIX-N.exec, .bloques, .tramos, .pcm,
# .pcm.inicio, .hilos, .estado, .interno (reader output), .notas.
#
# prints `repeticion N: primera_muestra_ms=X saludo_ms=Y correlacion=Z` and, at the end, `hilos:
# ...` with the thread names of the last repetition.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
output_result=
binary=
repetitions=3
wait_interval_ms=8000
event_signal=TERM
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --repeticiones) repetitions=$2; shift 2 ;;
    --espera-ms) wait_interval_ms=$2; shift 2 ;;
    --senal) event_signal=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
[ -n "$output_result" ] || { echo "error: --salida PREFIX is missing" >&2; exit 2; }
case "$event_signal" in TERM | INT) ;; *) echo "error: --senal needs TERM or INT" >&2; exit 2 ;; esac
case "$repetitions" in '' | *[!0-9]*) repetitions=0 ;; esac
[ "$repetitions" -gt 0 ] || { echo "error: --repeticiones needs an integer above zero" >&2; exit 2; }
if [ -z "$binary" ]; then
  binary="$directory_script/../target/release/blindtext"
fi
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")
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
  exec "$directory_script/audio-null.sh" -- "$0" --interno --salida "$output_result" \
    --binario "$binary" --repeticiones "$repetitions" --espera-ms "$wait_interval_ms" \
    --senal "$event_signal" --prefijo-atspi "$prefix_atspi"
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

setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_file /dev/null x 0 2>/dev/null
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber did not set the default sink" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
wait_period=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$wait_period" -lt 200 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3

number=1
while [ "$number" -le "$repetitions" ]; do
  name_prefix="$output_result-$number"
  : >"$name_prefix.interno"
  # A repetition only waits for its own recorder, also with what an earlier run left.
  : >"$name_prefix.grabador"
  setsid python3 "$directory_script/recording-sink.py" "$name_prefix.bloques" \
    --tramos "$name_prefix.tramos" --crudo "$name_prefix.pcm" --silencio-ms 1 \
    >"$name_prefix.grabador" 2>"$name_prefix.grabador.err" &
  recorder=$!
  groups="$groups $recorder"
  wait_file "$name_prefix.grabador" '^listo' 150 || {
    echo "error: the recorder got no audio from the sink" >&2
    cat "$name_prefix.grabador.err" >&2
    exit 1
  }
  # the monotonic time is recorded just before the reader's exec, which has a group of its own.
  setsid python3 -c '
import os, sys, time
file_path, binary = sys.argv[1], sys.argv[2]
with open(file_path, "w") as file_item:
    file_item.write(str(time.monotonic_ns()) + "\n")
os.execv(binary, [binary])
' "$name_prefix.exec" "$binary" >"$name_prefix.interno" 2>&1 &
  screen_reader=$!
  groups="$groups $screen_reader"
  sleep "$(LC_ALL=C awk -v ms="$wait_interval_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
  if ! kill -0 "$screen_reader" 2>/dev/null; then
    echo "error: the reader ended by itself in repetition $number" >&2
    cat "$name_prefix.interno" >&2
    exit 1
  fi
  for task in /proc/"$screen_reader"/task/*/comm; do
    cat "$task"
  done | sort >"$name_prefix.hilos"
  kill -"$event_signal" "$screen_reader" 2>/dev/null
  wait_child "$screen_reader" 100 "the reader"
  echo "$?" >"$name_prefix.estado"
  end_child "$recorder" 100 || { echo "error: the recorder failed in repetition $number" >&2; exit 1; }
  number=$((number + 1))
done

python3 - "$output_result" "$repetitions" "$wait_interval_ms" "$directory_script" <<'PY'
import subprocess
import sys

base, repetitions, wait_interval_ms, directory = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
greeting_state = []
failed = []
for number in range(1, repetitions + 1):
    name_prefix = f"{base}-{number}"
    try:
        exec_ns = int(open(name_prefix + ".exec", encoding="utf-8").read().strip())
    except (OSError, ValueError):
        print(f"repetition {number}: no time of exec")
        failed.append(number)
        continue
    with open(name_prefix + ".estado", encoding="utf-8") as file_item:
        status = file_item.read().strip()
    if status != "0":
        print(f"repetition {number}: the reader closed with {status}")
        failed.append(number)
    first_entry = None
    is_dirty = False
    try:
        for text_line in open(name_prefix + ".tramos", encoding="utf-8"):
            if text_line.startswith("tramo "):
                data_fields = dict(couple.split("=", 1) for couple in text_line.split()[1:])
                begin, end = int(data_fields["ns_inicio"]), int(data_fields["ns_fin"])
                # what ended before the start is of somebody else, and what sounded over it hides the reader
                is_dirty = is_dirty or begin < exec_ns < end
                if begin >= exec_ns:
                    first_entry = begin
                    break
    except (OSError, KeyError, ValueError):
        pass
    if is_dirty:
        print(f"repetition {number}: something already sounded when the reader started")
        failed.append(number)
        continue
    if first_entry is None:
        print(f"repetition {number}: the sink stayed silent")
        failed.append(number)
        continue
    first_ms = (first_entry - exec_ns) / 1e6
    output_result = subprocess.run(
        [sys.executable, f"{directory}/correlate-phrase.py", name_prefix + ".pcm", "Lector activo.",
         "--desde-ns", str(exec_ns), "--hasta-ns", str(exec_ns + wait_interval_ms * 1_000_000),
         "--umbral", "0.4"],
        capture_output=True, text=True, check=False,
    )
    spoken_text = output_result.stdout.strip()
    if spoken_text.startswith("inicio_ns="):
        data_fields = dict(couple.split("=", 1) for couple in spoken_text.split())
        greeting_ms = (int(data_fields["inicio_ns"]) - exec_ns) / 1e6
        greeting_state.append(greeting_ms)
        print(f"repeticion {number}: primera_muestra_ms={first_ms:.2f} "
              f"saludo_ms={greeting_ms:.2f} correlacion={data_fields['correlacion']}")
    else:
        print(f"repeticion {number}: primera_muestra_ms={first_ms:.2f} sin_correlacion ({spoken_text})")
        failed.append(number)
if greeting_state:
    greeting_state.sort()
    print(f"saludo_ms mediana={greeting_state[len(greeting_state) // 2]:.2f}")
with open(f"{base}-{repetitions}.hilos", encoding="utf-8") as file_item:
    print("hilos: " + " ".join(file_item.read().split()))
if failed:
    sys.exit(f"error: failed repetitions: {sorted(set(failed))}")
PY
