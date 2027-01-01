#!/bin/sh
# A series of the external measurement of a reader (blindtext or orca) against the null sink monitor
# (f01.016 and f01.037). Linux only. Same tool for both readers. According to --escenario:
#
# foco   `object:state-changed:focused` -> first frame with signal (the app moves the focus) eco
# key sent -> first frame with signal of the echo (the app leaves the input focused and the virtual
# keyboard types 12 letters per second) corte  key sent -> last sample with signal of the old voice
# (the app alternates two buttons with long names and the Control key cuts the phrase in progress)
# flecha key sent -> first frame with signal of the new row (the app leaves a list focused and the
# virtual keyboard sends down arrow) tab    Tab key sent -> first frame with signal of the new
# control (only with --aplicacion: the application does not move the focus, the virtual keyboard
# does; see scripts/application-toolkit.py)
#
# The key is sent by `drive-keys.py` through the virtual keyboard's fifo, which records its
# monotonic time in PREFIX.teclas before sending it. The audio is taken by `recording-sink.py`
# (monotonic time of each cycle of PipeWire's null sink monitor plus the position of the frame). The
# analysis is done by `scripts/analyze-external-measurement.py`.
#
# Usage: scripts/measure-external-focus.sh --sujeto blindtext|orca --salida PREFIX [--eventos N]
# [--escenario foco|eco|corte|flecha] [--intervalo-ms MS] [--tecleo-ms MS] [--tecla-corte HEX]
# [--binario PATH] [--aplicacion COMMAND] [--intervalo-teclas-ms MS] [--prefijo-atspi DIR]
# [--prefijo-pipewire DIR] [--audio-spd pulse|pipewire] [--velocidad N] [--opciones "TEXT"]
# --tecleo-ms is the interval of the echo typing (83 by default, 12 per second) and --tecla-corte
# the keysym of the cutting key (by default Control; with orca a letter is needed: Control and
# Escape do not interrupt it). --aplicacion launches that command (with `sh -c`, within the
# deadline) instead of the test GTK4 app, with the arrow and tab scenarios: it serves other toolkits
# (f06.030). --intervalo-teclas-ms (5000 by default) is the pause between keys in those two
# scenarios; --eventos is the number of keys. --intervalo-ms (3000 by default) is how often the gtk4
# app moves focus: with the previous phrase already finished, the first sound after the event is
# certainly from the new phrase. The app only moves focus (SIN_TEXTO=1); with SIN_TEXTO= empty it
# also types into the input. --audio-spd chooses speech-dispatcher's output: pipewire (by default
# here) or pulse. With pulse on the private pipewire-pulse, the sink monitor went silent on the VM
# (active streams, zeros): it could not be measured and the cause was not investigated; see the
# measurement document. --velocidad sets speech-dispatcher's DefaultRate (orca overrides it with its
# own: the one it uses is recorded). --opciones passes its value as is to `blindtext diagnostico
# hablar-foco` (only with --sujeto blindtext).
#
# Files it leaves, with the given prefix: PREFIX.eventos     focus observer PREFIX.teclas
# monotonic time of each key sent by the virtual keyboard PREFIX.bloques     sink recorder
# PREFIX.interno     hablar-foco output (blindtext only): its internal marks PREFIX.app
# application output (only with --aplicacion) PREFIX.notas       versions, speech-dispatcher
# configuration, effective quantum, cpu, logs
#
# Steps: scripts/audio-null.sh starts the session bus and pipewire with its null sink; inside,
# wireplumber (links the streams to the sink as on a desktop), headless gnome-shell, the virtual
# keyboard, the recorder, the observer, the reader and the test app. Everything is killed at the end
# and nothing touches the user's services.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
subject=
output_result=
scenario=foco
events=60
interval_ms=3000
typing_ms=83
key_cutoff=
binary=
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
audio_spd=pipewire
speed=
options_extra=
internal=0
application_command=
interval_keys=5000

while [ "$#" -gt 0 ]; do
  case "$1" in
    --sujeto) subject=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --eventos) events=$2; shift 2 ;;
    --escenario) scenario=$2; shift 2 ;;
    --tecleo-ms) typing_ms=$2; shift 2 ;;
    --tecla-corte) key_cutoff=$2; shift 2 ;;
    --intervalo-ms) interval_ms=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --audio-spd) audio_spd=$2; shift 2 ;;
    --velocidad) speed=$2; shift 2 ;;
    --opciones) options_extra=$2; shift 2 ;;
    --aplicacion) application_command=$2; shift 2 ;;
    --intervalo-teclas-ms) interval_keys=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,40p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
case "$subject" in blindtext | orca) ;; *) echo "error: --sujeto needs blindtext or orca" >&2; exit 2 ;; esac
case "$scenario" in foco | eco | corte | flecha | tab) ;; *) echo "error: --escenario needs foco, eco, corte, flecha or tab" >&2; exit 2 ;; esac
[ -n "$output_result" ] || { echo "error: --salida PREFIX is missing" >&2; exit 2; }
case "$audio_spd" in pulse | pipewire) ;; *) echo "error: --audio-spd needs pulse or pipewire" >&2; exit 2 ;; esac
for number in "$events" "$interval_ms" "$interval_keys"; do
  case "$number" in '' | *[!0-9]*) echo "error: invalid number: $number" >&2; exit 2 ;; esac
done
if [ "$subject" = blindtext ]; then
  [ -n "$binary" ] || binary="$directory_script/../target/release/blindtext"
  [ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
  binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")
else
  [ -x "$prefix_atspi/bin/orca" ] || { echo "error: orca is missing in $prefix_atspi/bin" >&2; exit 2; }
fi
mkdir -p "$(dirname -- "$output_result")" || exit 2
output_result=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd)/$(basename -- "$output_result")

if [ "$internal" -eq 0 ]; then
  [ -d "$prefix_pipewire/lib/spa-0.2" ] || { echo "error: the pipewire prefix $prefix_pipewire is missing" >&2; exit 2; }
  PATH="$prefix_pipewire/bin:$PATH"
  LD_LIBRARY_PATH="$prefix_pipewire/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$prefix_pipewire/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$prefix_pipewire/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$prefix_pipewire/share/pipewire"
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  # the at-spi libraries of the prefix go in the whole environment, as in speak-focus-tests.sh
  export LD_LIBRARY_PATH="$prefix_atspi/lib:$LD_LIBRARY_PATH"
  export XDG_DATA_DIRS="$prefix_atspi/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  exec "$directory_script/audio-null.sh" -- "$0" --interno --sujeto "$subject" --salida "$output_result" \
    --eventos "$events" --escenario "$scenario" --intervalo-ms "$interval_ms" \
    --tecleo-ms "$typing_ms" --tecla-corte "$key_cutoff" --binario "$binary" \
    --prefijo-atspi "$prefix_atspi" --audio-spd "$audio_spd" --velocidad "$speed" \
    --opciones "$options_extra" --aplicacion "$application_command" --intervalo-teclas-ms "$interval_keys"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh.
groups=
# shellcheck disable=SC2329 # the trap calls it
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

notes="$output_result.notas"
: >"$notes"
wait_file() { # wait_file ARCHIVO PATRON DECIMAS
  wait_period=0
  until grep -q "$2" "$1" 2>/dev/null; do
    [ "$wait_period" -lt "$3" ] || return 1
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
}

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
# Xwayland vuelve a publicar DISPLAY. PulseAudio puede trabar GNOME al detectar SSH.
unset DISPLAY SSH_CONNECTION SSH_CLIENT SSH_TTY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>>"$notes"

{
  echo "sujeto: $subject"
  echo "fecha: $(date -Is)"
  echo "equipo: $(uname -srm); vcpu $(nproc); $(awk '/model name/{print; exit}' /proc/cpuinfo | cut -d: -f2)"
  awk '/^MemTotal:/ { print "memory_kib:", $2 }' /proc/meminfo
  echo "pipewire servidor: $(pipewire --version 2>&1 | tr '\n' ' ')"
  gnome-shell --version
  espeak-ng --version | head -1
  echo "escenario: $scenario"
  echo "intervalo_ms: $interval_ms eventos_pedidos: $events"
} >>"$notes"

# session manager: links each stream to the sink (the only audio node is the null sink).
setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber did not set the default sink" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done

if [ "$subject" = orca ] && [ "$audio_spd" = pulse ]; then
  setsid pipewire-pulse >"$XDG_RUNTIME_DIR/pipewire-pulse.log" 2>&1 &
  groups="$groups $!"
  wait_file /dev/null x 0 2>/dev/null
  wait_period=0
  until [ -S "$XDG_RUNTIME_DIR/pulse/native" ]; do
    [ "$wait_period" -lt 100 ] || { echo "error: pipewire-pulse did not open its socket" >&2; exit 1; }
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
fi

setsid gnome-shell --headless --wayland --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
wait_period=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$wait_period" -lt 200 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3

# command fifo and file of each key's time, for the scenarios that send keys.
fifo_keyboard="$XDG_RUNTIME_DIR/teclado.fifo"
mkfifo "$fifo_keyboard"
: >"$output_result.teclas"
export TECLADO_ORDENES="$fifo_keyboard" TECLADO_EVENTOS="$output_result.teclas"
setsid python3 "$directory_script/gnome-virtual-keyboard.py" >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
keyboard=$!
groups="$groups $keyboard"
wait_file "$XDG_RUNTIME_DIR/teclado-virtual.log" '^listo' 400 || {
  echo "error: the virtual keyboard could not be opened" >&2
  cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2
  exit 1
}

# sink monitor recorder
: >"$XDG_RUNTIME_DIR/grabador.out"
setsid python3 "$directory_script/recording-sink.py" "$output_result.bloques" --tramos "$output_result.tramos" \
  --crudo "$output_result.pcm" --silencio-ms 1 --cierre-estricto >"$XDG_RUNTIME_DIR/grabador.out" 2>"$XDG_RUNTIME_DIR/grabador.err" &
recorder=$!
groups="$groups $recorder"
wait_file "$XDG_RUNTIME_DIR/grabador.out" '^listo' 150 || {
  echo "error: the recorder got no audio from the sink" >&2
  cat "$XDG_RUNTIME_DIR/grabador.err" >&2
  exit 1
}

# focus event observer
setsid python3 "$directory_script/observer-focus-atspi.py" "$output_result.eventos" >"$XDG_RUNTIME_DIR/observador.out" 2>"$XDG_RUNTIME_DIR/observador.err" &
observer=$!
groups="$groups $observer"
wait_file "$XDG_RUNTIME_DIR/observador.out" '^listo' 100 || {
  echo "error: the observer was not ready" >&2
  cat "$XDG_RUNTIME_DIR/observador.err" >&2
  exit 1
}

screen_reader=
dispatcher=
if [ "$subject" = blindtext ]; then
  : >"$output_result.interno"
  # shellcheck disable=SC2086 # the extra options are split by words on purpose
  setsid "$binary" diagnostico hablar-foco --eventos "$((events + 20))" $options_extra >"$output_result.interno" 2>"$output_result.errores" &
  screen_reader=$!
  groups="$groups $screen_reader"
  wait_file "$output_result.interno" '^listo:' 300 || {
    echo "error: hablar-foco was not ready in 30 seconds" >&2
    cat "$output_result.errores" >&2
    exit 1
  }
else
  # private speech-dispatcher: its own configuration, without touching the user's.
  configuration="$XDG_CONFIG_HOME/speech-dispatcher"
  mkdir -p "$configuration" "$XDG_RUNTIME_DIR/speech-dispatcher"
  cp /etc/speech-dispatcher/speechd.conf "$configuration/speechd.conf"
  {
    echo
    echo '# --- overrides of scripts/measure-external-focus.sh'
    echo "AudioOutputMethod \"$audio_spd\""
    echo 'DefaultModule espeak-ng'
    echo 'DisableAutoSpawn'
    [ -z "$speed" ] || echo "DefaultRate $speed"
  } >>"$configuration/speechd.conf"
  # Keep the foreground dispatcher and its workers in a private session.
  setsid speech-dispatcher --run-single --communication-method unix_socket \
    --socket-path "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" \
    --config-dir "$configuration" --log-level 3 --log-dir "$XDG_RUNTIME_DIR/spd-log" --timeout 0 \
    >"$XDG_RUNTIME_DIR/speech-dispatcher.out" 2>&1 &
  dispatcher=$!
  groups="$groups $dispatcher"
  wait_period=0
  until [ -S "$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock" ]; do
    [ "$wait_period" -lt 100 ] || { echo "error: speech-dispatcher did not open its socket" >&2; cat "$XDG_RUNTIME_DIR/speech-dispatcher.out" >&2; exit 1; }
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
  export SPEECHD_ADDRESS="unix_socket:$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock"
  # Orca keeps its factory values: modifier echo turned on is what makes a control key interrupt
  # speech (with echo off, Orca keeps talking and the key does not cut it). Orca 51.1 from the
  # prefix, with its libraries and modules.
  pythonpaths=$(find "$prefix_atspi/lib" -type d \( -name site-packages -o -name dist-packages \) -print | paste -sd:)
  setsid env GI_TYPELIB_PATH="$prefix_atspi/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}" \
    PYTHONPATH="$pythonpaths${PYTHONPATH:+:$PYTHONPATH}" \
    python3 "$prefix_atspi/bin/orca" >"$XDG_RUNTIME_DIR/orca.log" 2>&1 &
  screen_reader=$!
  groups="$groups $screen_reader"
  wait_period=0
  # Orca is ready when its greeting opens a playback stream in PipeWire.
  until pw-cli ls Node 2>/dev/null | grep -q 'media.class = "Stream/Output/Audio"'; do
    kill -0 "$screen_reader" 2>/dev/null || { echo "error: orca ended when it started" >&2; cat "$XDG_RUNTIME_DIR/orca.log" >&2; exit 1; }
    [ "$wait_period" -lt 300 ] || {
      echo "error: orca was not ready in 30 seconds" >&2
      cat "$XDG_RUNTIME_DIR/orca.log" >&2
      ls -la "$XDG_RUNTIME_DIR/speech-dispatcher" >&2
      cat "$XDG_RUNTIME_DIR/speech-dispatcher.out" "$XDG_RUNTIME_DIR"/spd-log/*.log >&2 2>/dev/null
      exit 1
    }
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
  # that it finishes its greeting and opens its audio stream before the series.
  sleep 6
fi

ticks_process() {
  awk '{ sub(/^.*\) /, ""); print $12 + $13 }' "/proc/$1/stat" 2>/dev/null
}

# Sample only the reader and speech processes in their private sessions.
record_reader_resources() {
  resource_stage=$1
  printf 'reader_resources: stage=%s clock_ticks=%s uptime_s=%s reader_pid=%s dispatcher_pid=%s\n' \
    "$resource_stage" "$(getconf CLK_TCK)" "$(cut -d ' ' -f1 /proc/uptime)" "$screen_reader" "$dispatcher"
  ps --sid "$screen_reader${dispatcher:+,$dispatcher}" -o pid= -o comm= |
    while read -r pid process; do
      cpu_ticks=$(ticks_process "$pid") || continue
      awk -v pid="$pid" -v process="$process" -v cpu_ticks="$cpu_ticks" '
        /^VmRSS:/ { rss = $2 }
        /^VmHWM:/ { peak = $2 }
        END {
          if (rss != "" && peak != "") {
            printf "reader_process: pid=%s process=%s cpu_ticks=%s ", pid, process, cpu_ticks
            printf "rss_kib=%s peak_rss_kib=%s\n", rss, peak
          }
        }
      ' "/proc/$pid/status" 2>/dev/null
    done
}

# the application, depending on the scenario: focus that moves, input waiting for keys, two long
# buttons that alternate, or a list of 40 rows.
case "$scenario" in
  foco)
    seconds=$(( (events + 3) * interval_ms / 1000 + 3 ))
    environment_app="SIN_TEXTO=${SIN_TEXTO-1} INTERVALO_MS=$interval_ms ESCENARIO=foco"
    ;;
  eco)
    seconds=$(( events * typing_ms / 1000 + 14 ))
    environment_app="SIN_TEXTO=1 SOLO_ENTRADA=1 INTERVALO_MS=$interval_ms ESCENARIO=foco"
    ;;
  corte)
    seconds=$(( events * 12 / 10 + 14 ))
    environment_app="SIN_TEXTO=1 INTERVALO_MS=1200 ESCENARIO=corte"
    ;;
  flecha)
    # an arrow every 5 s: everything said about a row ends before the next arrow.
    seconds=$(( events * interval_keys / 1000 + 14 ))
    environment_app="SIN_TEXTO=1 INTERVALO_MS=$interval_ms ESCENARIO=lista"
    ;;
  tab)
    [ -n "$application_command" ] || { echo "error: the tab scenario needs --aplicacion" >&2; exit 2; }
    seconds=$(( events * interval_keys / 1000 + 14 ))
    environment_app="SIN_TEXTO=1 INTERVALO_MS=$interval_ms"
    ;;
esac
# The time when the application ends goes to a file, in the clock of the keys. What timeout tells goes to
# another one, because the application may run a timeout of its own.
application_end="$XDG_RUNTIME_DIR/aplicacion.fin"
application_limit="$XDG_RUNTIME_DIR/aplicacion.plazo"
# shellcheck disable=SC2016 # the shell of the application expands it
run_application='end=$1 told=$2 limit=$3; shift 3
  timeout -v -k 5 "$limit" sh -c '"'"'exec "$@" 2>&3 3>&-'"'"' sh "$@" 3>&2 2>"$told"; status=$?
  python3 -c "import time; print(time.monotonic_ns())" >"$end"; echo "salida: $status"; exit "$status"'
# shellcheck disable=SC2086 # the application's environment is split by words on purpose
if [ -n "$application_command" ]; then
  # the application output goes to PREFIX.app, with its exit code at the end.
  setsid sh -c "$run_application" sh "$application_end" "$application_limit" "$seconds" sh -c "$application_command" >"$output_result.app" 2>&1 &
else
  env $environment_app setsid sh -c "$run_application" sh "$application_end" "$application_limit" "$seconds" \
    python3 "$directory_script/test-application-gtk.py" 4 "$seconds" >"$XDG_RUNTIME_DIR/gtk4.log" 2>&1 &
fi
application_layer=$!
groups="$groups $application_layer"
start_series=$(cut -d ' ' -f1 /proc/uptime)
ticks_start=$(ticks_process "$screen_reader")
record_reader_resources begin >>"$notes"
sleep 2
kill -USR1 "$keyboard" 2>/dev/null
# the virtual keyboard driver sends the scenario's keys through the fifo.
driver=
if [ "$scenario" != foco ]; then
  interval_conduction=
  case "$scenario" in
    eco) mode_conduction=teclear; interval_conduction="--intervalo-ms $typing_ms" ;;
    corte) mode_conduction=corte; [ -z "$key_cutoff" ] || interval_conduction="--simbolo $key_cutoff" ;;
    flecha) mode_conduction=flecha; interval_conduction="--intervalo-ms $interval_keys" ;;
    tab) mode_conduction=tab; interval_conduction="--intervalo-ms $interval_keys" ;;
  esac
  # shellcheck disable=SC2086 # the typing interval is split by words on purpose
  setsid python3 "$directory_script/drive-keys.py" "$fifo_keyboard" "$mode_conduction" \
    --teclas "$events" $interval_conduction >"$XDG_RUNTIME_DIR/conductor.log" 2>&1 &
  driver=$!
  groups="$groups $driver"
fi

# the effective quantum and the audio nodes, with the series running.
sleep 8
{
  echo "--- pw-metadata settings"
  pw-metadata -n settings 2>&1
  echo "--- audio nodes (pw-dump): name, class, quantum and latency"
  pw-dump 2>/dev/null | python3 -c '
import json, sys
for o in json.load(sys.stdin):
    if o.get("type") != "PipeWire:Interface:Node":
        continue
    p = o.get("info", {}).get("props", {})
    if p.get("media.class", "").startswith(("Stream/", "Audio/")):
        print(o["id"], p.get("node.name"), p.get("media.class"), "latency=" + str(p.get("node.latency")),
              "quantum=" + str(p.get("clock.quantum-limit", "")), "rate=" + str(p.get("audio.rate", "")),
              "app=" + str(p.get("application.name", "")))
'
  echo "--- parameters of the streams (format)"
  pw-cli ls Node 2>/dev/null | grep -E "node.name|node.latency|media.class" | head -60
} >>"$notes" 2>&1

wait "$application_layer"
application_status=$?
sleep 2
# Capture usage before the reader exits and its process counters disappear.
record_reader_resources end >>"$notes"
cpu_ticks=$(ticks_process "$screen_reader")
if [ -n "$cpu_ticks" ] && [ -n "$ticks_start" ]; then
  echo "cpu_lector: ticks=$((cpu_ticks - ticks_start)) segundos=$(LC_ALL=C awk -v i="$start_series" 'NR == 1 { printf "%.1f", $1 - i }' /proc/uptime) clk_tck=$(getconf CLK_TCK)" >>"$notes"
fi
current_status=0
# The compositor took every key that was asked for. The ones that change the window are not confirmed.
if [ -n "$driver" ]; then
  wait_child "$driver" 50 "the driver of the keys" ||
    { echo "error: the driver of the keys failed" >&2; cat "$XDG_RUNTIME_DIR/conductor.log" >&2; current_status=1; }
  sent=$(grep -c '^confirmada ' "$output_result.teclas")
  [ "$sent" -ge "$events" ] || { echo "error: $sent keys of $events were sent" >&2; current_status=1; }
  # A key without the application went to the desktop, and nothing of this series answered it.
  # The analysis only takes the keys of the scenario, with the symbol that they have to have.
  asked_key=
  [ "$scenario" != corte ] || asked_key=$key_cutoff
  recognized=$(python3 - "$directory_script/analyze-external-measurement.py" "$output_result.teclas" "$scenario" "$asked_key" <<'PY'
import runpy
import sys

read_keys = runpy.run_path(sys.argv[1])["read_keys"]
print(len(read_keys(*sys.argv[2:])))
PY
  ) || current_status=1
  [ "${recognized:-0}" -ge "$events" ] ||
    { echo "error: the analysis recognizes ${recognized:-0} keys of $events" >&2; current_status=1; }
  last_key=$(sed -n 's/^confirmada ns=\([0-9]*\) .*/\1/p' "$output_result.teclas" | tail -1)
  [ "${last_key:-0}" -lt "$(cat "$application_end")" ] ||
    { echo "error: the application ended before the last key" >&2; current_status=1; }
fi
if [ "$subject" = blindtext ]; then
  # The exit shortcut is left out of the scenario keys. A normal shutdown dumps marks.
  printf '%s\n' 'escenario: fin' >>"$output_result.teclas"
  if kill -0 "$screen_reader" 2>/dev/null; then
    timeout 3s sh -c 'printf "%s\n" "pulsar FF63" "tecla 71" "soltar FF63" > "$1"' sh "$fifo_keyboard"
    for wait_period in 1 2 3 4 5 6 7 8 9 10; do
      kill -0 "$screen_reader" 2>/dev/null || break
      sleep 0.5
    done
  fi
  close_child "$screen_reader" 100 "the reader" || current_status=1
  [ "$child_status" -eq 0 ] || [ "$current_status" -ne 0 ] || current_status=$child_status
fi
if [ "$subject" = orca ]; then
  kill -0 "$screen_reader" 2>/dev/null || { echo "error: orca ended before the scenario" >&2; current_status=1; }
  {
    echo "--- orca"
    "$prefix_atspi/bin/orca" --version 2>&1 | head -1
    echo "--- speech-dispatcher"
    speech-dispatcher --version 2>&1 | head -1
    echo "AudioOutputMethod: $audio_spd (config in $XDG_CONFIG_HOME/speech-dispatcher/speechd.conf)"
    grep -v '^#' "$XDG_CONFIG_HOME/speech-dispatcher/speechd.conf" | grep -v '^$' | grep -E 'DefaultRate|DefaultModule|AudioOutputMethod|AudioPulseMinLength|DefaultPitch|DefaultVolume|DefaultLanguage'
    grep -v '^#' /etc/speech-dispatcher/modules/espeak-ng.conf | grep -v '^$'
    echo "--- log of speech-dispatcher (end)"
    tail -25 "$XDG_RUNTIME_DIR"/spd-log/speech-dispatcher.log 2>/dev/null
    echo "--- orca.log (final)"
    tail -15 "$XDG_RUNTIME_DIR/orca.log"
    echo "--- speech settings of orca"
    grep -rh -E '"(rate|family|established|speechServerFactory|speechServerInfo|enableSpeech|verbalizePunctuationStyle|speakProgressBarUpdates)"' "$XDG_DATA_HOME/orca/" 2>/dev/null | head
  } >>"$notes" 2>&1
else
  echo "--- blindtext --version" >>"$notes"
  "$binary" --version >>"$notes" 2>&1
fi
for registration in gnome-shell gtk4 wireplumber grabador.err observador.err; do
  if [ -s "$XDG_RUNTIME_DIR/$registration.log" ] || [ -s "$XDG_RUNTIME_DIR/$registration" ]; then
    echo "--- $registration (final)" >>"$notes"
    tail -6 "$XDG_RUNTIME_DIR/$registration.log" "$XDG_RUNTIME_DIR/$registration" 2>/dev/null >>"$notes"
  fi
done
# orderly shutdown of the two observers so they write their summary.
for watcher in "$recorder" "$observer"; do
  end_child "$watcher" 100 || { echo "error: an observer of the series failed when it closed" >&2; current_status=1; }
done
# The application ends by the time limit of this bench, which timeout tells, or well.
[ "$application_status" -ne 124 ] || ! grep -q '^timeout: .*TERM' "$application_limit" || application_status=0
case "$application_status" in
  0) ;;
  *) echo "error: the application ended with $application_status" >&2; current_status=1 ;;
esac
exit "$current_status"
