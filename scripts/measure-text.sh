#!/bin/sh
# runs the text scenario of the gtk4 app against the real reader (or the diagnostic), with the keys
# sent by the virtual keyboard, and leaves the sink audio, the time of each step and what the reader
# said. Linux only.
#
# usage: scripts/measure-text.sh --salida PREFIX [--comando lector|hablar-foco]
#        [--binario PATH] [--modo pasos|flecha|atajos|donde-estoy|flujo|flujo-inverso|control-relacion|valor-gtk3|valor-gtk4] [--repeticiones N] [--intervalo-ms MS]
#        [--senal TERM|KILL] [--tecla-lector insert|caps] [--voz espeak|daniela|mixta|rhvoice]
#        [--espera-ms MS] [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# the scenario opens a window with a three-line text field (the middle one empty) and a single-line
# entry. `--modo pasos` moves up and down lines, moves by character and by word, types a letter,
# deletes it with backspace, types another and deletes it with delete; `--modo atajos` goes through
# the reader's shortcuts and `--modo donde-estoy` repeats them for measurement; `--modo flecha`
# moves down lines --repeticiones times to measure latency. Each step records its time in
# PREFIX.pasos and each key in PREFIX.teclas.
#
# files: PREFIX.pasos, .pcm (raw sink audio and its .inicio), .bloques, .tramos, .interno (output
# of the reader or diagnostic), .teclas, .app.log and .hilos.
#
# with --comando hablar-foco it runs the diagnostic with --eventos 600: its internal output has the
# `dicho` lines with the exact phrase of each cause, and the cursor text marks.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
output_result=
reader_command=lector
operation_mode=pasos
event_signal=TERM
repetitions=32
interval_ms=700
binary=
wait_interval_ms=1500
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0
key_reader=insert
voice=espeak

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --comando) reader_command=$2; shift 2 ;;
    --modo) operation_mode=$2; shift 2 ;;
    --senal) event_signal=$2; shift 2 ;;
    --repeticiones) repetitions=$2; shift 2 ;;
    --intervalo-ms) interval_ms=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --espera-ms) wait_interval_ms=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --tecla-lector) key_reader=$2; shift 2 ;;
    --voz) voice=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
[ -n "$output_result" ] || { echo "error: --salida PREFIX is missing" >&2; exit 2; }
case "$reader_command" in lector | hablar-foco) ;; *) echo "error: --comando needs lector or hablar-foco" >&2; exit 2 ;; esac
case "$operation_mode" in pasos | flecha | atajos | donde-estoy | corte-decirtodo | flujo | flujo-inverso | control-relacion | valor-gtk3 | valor-gtk4) ;; *) echo "error: --modo needs pasos, flecha, atajos, donde-estoy, corte-decirtodo, flujo, flujo-inverso, control-relacion, valor-gtk3 or valor-gtk4" >&2; exit 2 ;; esac
case "$key_reader" in insert | caps) ;; *) echo "error: --tecla-lector needs insert or caps" >&2; exit 2 ;; esac
case "$voice" in espeak | daniela | mixta | rhvoice) ;; *) echo "error: --voz needs espeak, daniela, mixta or rhvoice" >&2; exit 2 ;; esac
case "$event_signal" in TERM | KILL) ;; *) echo "error: --senal needs TERM or KILL" >&2; exit 2 ;; esac
# Without a repetition there is nothing to measure.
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
    --comando "$reader_command" --binario "$binary" --espera-ms "$wait_interval_ms" \
    --modo "$operation_mode" --repeticiones "$repetitions" --intervalo-ms "$interval_ms" \
    --senal "$event_signal" --prefijo-atspi "$prefix_atspi" --tecla-lector "$key_reader" --voz "$voice"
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

# with Caps Lock as the reader key, the preference comes from the file, as in the service.
if [ "$key_reader" = caps ]; then
  XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config"
  export XDG_CONFIG_HOME
  "$binary" config poner tecla-lector bloqueo-mayusculas >"$output_result.config" 2>&1 || {
    echo "error: tecla-lector could not be put in the file of preferences" >&2
    cat "$output_result.config" >&2
    exit 1
  }
fi
# the voice also comes from the isolated session's preferences file (decision 0072).
if [ "$voice" != espeak ]; then
  XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config"
  export XDG_CONFIG_HOME
  "$binary" config poner voz "$voice" >>"$output_result.config" 2>&1 || {
    echo "error: voz could not be put in the file of preferences" >&2
    cat "$output_result.config" >&2
    exit 1
  }
fi

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null

setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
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
sleep 6

# headless gnome has no keyboard: without a virtual one no window receives focus. The portal's
# RemoteDesktop session sometimes fails; it is retried with a new process. The fifo carries the
# script's key commands.
fifo_keyboard="$XDG_RUNTIME_DIR/teclado.fifo"
mkfifo "$fifo_keyboard"
: >"$output_result.teclas"
export TECLADO_ORDENES="$fifo_keyboard" TECLADO_EVENTOS="$output_result.teclas"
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
  end_child "$keyboard" 50
  keyboard=""
  sleep 1
  attempt=$((attempt + 1))
done
[ -n "$keyboard" ] || {
  echo "error: the virtual keyboard could not be opened" >&2
  cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2
  exit 1
}

: >"$output_result.pasos"
setsid python3 "$directory_script/recording-sink.py" "$output_result.bloques" \
  --tramos "$output_result.tramos" --crudo "$output_result.pcm" --silencio-ms 1 --cierre-estricto \
  >"$XDG_RUNTIME_DIR/grabador.out" 2>"$XDG_RUNTIME_DIR/grabador.err" &
recorder=$!
groups="$groups $recorder"
wait_file "$XDG_RUNTIME_DIR/grabador.out" '^listo' 150 || {
  echo "error: the recorder got no audio from the sink" >&2
  cat "$XDG_RUNTIME_DIR/grabador.err" >&2
  exit 1
}

scenario=texto
events=600
driver=$operation_mode
provider=
if [ "$operation_mode" = flujo ] || [ "$operation_mode" = flujo-inverso ]; then
  scenario=flujo
  events=3
  driver=flujo
fi
if [ "$operation_mode" = control-relacion ]; then
  events=4
fi
if [ "$operation_mode" = flujo-inverso ] || [ "$operation_mode" = control-relacion ]; then
  bus="unix:path=$XDG_RUNTIME_DIR/banco-texto.sock"
  setsid dbus-daemon --session --nofork --address="$bus" >"$output_result.bus.log" 2>&1 &
  groups="$groups $!"
  wait_period=0
  while [ ! -S "$XDG_RUNTIME_DIR/banco-texto.sock" ] && [ "$wait_period" -lt 100 ]; do
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
  [ -S "$XDG_RUNTIME_DIR/banco-texto.sock" ] || exit 1
  export AT_SPI_BUS_ADDRESS="$bus" ATSPI_DISABLE_P2P=1
  setsid python3 "$directory_script/benchmark-fake-application.py" \
    --escenario "$operation_mode" --eventos "$events" --pausa-ms 3200 --jitter-ms 0 >"$output_result.proveedor" 2>&1 &
  provider=$!
  groups="$groups $provider"
  wait_file "$output_result.proveedor" '^listo:' 100 || exit 1
fi

case "$operation_mode" in
  valor-gtk3 | valor-gtk4)
    [ "$reader_command" = lector ] || { echo "error: the values are checked with the reader"; exit 2; }
    BLINDTEXT_REGISTRAR_DICHOS="$output_result.dichos"
    rm -f -- "$output_result.dichos"
    export BLINDTEXT_REGISTRAR_DICHOS
    ;;
esac
if [ "$reader_command" = hablar-foco ]; then
  setsid "$binary" diagnostico hablar-foco --eventos "$events" --voz "$voice" >"$output_result.interno" 2>&1 &
else
  setsid "$binary" >"$output_result.interno" 2>&1 &
fi
screen_reader=$!
groups="$groups $screen_reader"
sleep "$(LC_ALL=C awk -v ms="$wait_interval_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
kill -0 "$screen_reader" 2>/dev/null || {
  echo "error: the reader ended before the application" >&2
  cat "$output_result.interno" >&2
  exit 1
}
if [ "$reader_command" = hablar-foco ]; then
  wait_file "$output_result.interno" "^motor_voz: nombre=$voice$" 80 || {
    echo "error: the diagnostic did not start with the requested voice ($voice)" >&2
    cat "$output_result.interno" >&2
    exit 1
  }
fi
for task in /proc/"$screen_reader"/task/*/comm; do
  cat "$task"
done | sort >"$output_result.hilos"

# The value scenarios run alone, one GTK version per session.
case "$operation_mode" in
  valor-gtk3 | valor-gtk4)
    version=${operation_mode#valor-gtk}
    setsid python3 "$directory_script/probe-value-atspi.py" >"$output_result.valores" 2>&1 &
    groups="$groups $!"
    wait_file "$output_result.valores" '^listo$' 60 || {
      echo "error: the probe of values did not open" >&2
      cat "$output_result.valores" >&2
      exit 1
    }
    setsid timeout 45 python3 "$directory_script/test-application-value-gtk.py" "$version" \
      >"$output_result.pasos" 2>"$output_result.app.log" &
    application_layer=$!
    groups="$groups $application_layer"
    wait_file "$output_result.pasos" '^[0-9][0-9]* ventana$' 200 || {
      echo "error: the application of values did not open its window" >&2
      cat "$output_result.app.log" >&2
      exit 1
    }
    sleep 2
    kill -USR1 "$keyboard" || exit 1
    wait_file "$output_result.pasos" ' valor-25-sin-foco ' 350 || {
      echo "error: the application of values did not get to the last step" >&2
      exit 1
    }
    sleep 1
    timeout 3 python3 "$directory_script/drive-text.py" "$fifo_keyboard" \
      --modo salir --tecla-lector "$key_reader" || exit 1
    wait "$application_layer" || {
      echo "error: the application of values failed or ran out of time" >&2
      cat "$output_result.app.log" >&2
      exit 1
    }
    grep -q ' foco-deslizador foco_deslizador=True$' "$output_result.pasos" || {
      echo "error: the slider did not get the focus" >&2
      exit 1
    }
    for input_value in 12.75 37.5 81.25; do
      grep -Fq " valor-$input_value foco_deslizador=True" "$output_result.pasos" || {
        echo "error: the slider did not have the focus when it changed to $input_value" >&2
        exit 1
      }
    done
    grep -q ' pierde-foco foco_deslizador=False$' "$output_result.pasos" || {
      echo "error: the slider did not lose the focus" >&2
      exit 1
    }
    wait_file "$output_result.dichos" 'Lector cerrado\.$' 60 || {
      echo "error: the reader did not leave the record of what it said when it closed" >&2
      exit 1
    }
    wait_child "$screen_reader" 100 "the reader" || exit 1
    close_recorder "$recorder" "$XDG_RUNTIME_DIR/grabador.err" || exit 1
    # each value is said in its own step while the slider has the focus, and the last one is not
    python3 -I "$directory_script/acceptance/lib/judge.py" value-slider \
      "$output_result.dichos" "$output_result" || exit 1
    echo "done: steps in $output_result.pasos, phrases in $output_result.dichos, audio in $output_result.pcm"
    exit 0
    ;;
esac

# the app opens the text scenario's window; the driver sends the keys through the fifo.
if [ -n "$provider" ]; then
  export GTK_A11Y=none
fi
PASO_ARCHIVO="$output_result.pasos" ESCENARIO="$scenario" setsid \
  python3 "$directory_script/test-application-gtk.py" 4 120 >"$output_result.app.log" 2>&1 &
application_layer=$!
groups="$groups $application_layer"
wait_period=0
until grep -q '^[0-9]* texto-ventana$' "$output_result.pasos" 2>/dev/null; do
  [ "$wait_period" -lt 200 ] || { echo "error: the application did not open the window of text" >&2; cat "$output_result.app.log" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
# with the window already open, the virtual keyboard activates it if the compositor did not.
sleep 2
kill -USR1 "$keyboard" 2>/dev/null
sleep 1
if [ "$event_signal" = KILL ]; then
  # the reader dies abruptly: the compositor must release its captures.
  kill -KILL "$screen_reader" 2>/dev/null
  wait "$screen_reader" 2>/dev/null
  echo "$?" >"$output_result.estado"
  sleep 1
fi
if [ -n "$provider" ]; then
  kill -USR1 "$provider" || exit 1
  wait_file "$output_result.proveedor" '^emitido: causa=1 ' 50 || exit 1
  sleep 0.4
fi
BLINDTEXT_FOCOS_BANCO="$output_result.proveedor" python3 "$directory_script/drive-text.py" "$fifo_keyboard" "$output_result.pasos" \
  --modo "$driver" --repeticiones "$repetitions" --intervalo-ms "$interval_ms" \
  --tecla-lector "$key_reader" --lector-pid "$screen_reader" || {
  echo "error: the driver of the keys failed" >&2
  exit 1
}
sleep 1
failed=0
close_child "$application_layer" 100 "the application" || failed=1
sleep 1
# A reader that was killed has already ended, and its number may be of another process.
if [ "$event_signal" != KILL ]; then
  close_child "$screen_reader" 100 "the reader" || failed=1
  echo "$child_status" >"$output_result.estado"
fi
close_recorder "$recorder" "$XDG_RUNTIME_DIR/grabador.err" || failed=1
[ "$failed" -eq 0 ] || exit 1

echo "done: steps in $output_result.pasos, audio in $output_result.pcm"
cat "$output_result.pasos"
