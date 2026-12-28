#!/bin/sh
# measures the restart of the reader service: from the process death to the first sample of the
# greeting on the sink, with SIGKILL and with a provoked panic, and checks that the keyboard comes
# back when the service stops. Linux only; uses the user's systemd session manager.
#
# uso: scripts/measure-restart.sh --salida PREFIJO [--binario RUTA] [--repeticiones N]
#        [--panicos N] [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# inside a private session (scripts/audio-null.sh) it starts wireplumber, headless gnome-shell, the
# virtual keyboard and the text app, and starts its own temporary unit, with this session's
# environment and the same restart options as blindtext.service. The reader installed on the
# account, its service and the manager's environment are not touched. Each repetition kills the
# process (SIGKILL) or leaves it a panic file, and measures from the exit time reported by systemd
# (`ExecMainExitTimestampMonotonic`) to the first signal segment of the next greeting.
#
# files: PREFIJO.pcm (raw), .inicio, .tramos, .bloques, .pasos (app), .ciclos (one line per
# measurement: `tipo exit_ns saludo_ns ms`) and .notas.
#
# at the end it stops the service and sends an arrow through the virtual keyboard: the app must see
# it, and if it does not see it the script ends with an error.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
output_result=
binary="$root/target/release/blindtext"
repetitions=12
panics=2
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --repeticiones) repetitions=$2; shift 2 ;;
    --panicos) panics=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
[ -n "$output_result" ] || { echo "error: falta --salida PREFIJO" >&2; exit 2; }
for number in "$repetitions" "$panics"; do
  case "$number" in '' | *[!0-9]*) echo "error: número inválido: $number" >&2; exit 2 ;; esac
done
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }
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
    --binario "$binary" --repeticiones "$repetitions" --panicos "$panics" \
    --prefijo-atspi "$prefix_atspi"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh.
groups=
# The unit of this run, once it exists. Nothing else of the account is stopped.
measured_unit=
measured_unit_file=
clean_up() {
  trap '' HUP INT TERM
  if [ -n "$measured_unit_file" ]; then
    administrator stop "$measured_unit" 2>/dev/null
    rm -f -- "$measured_unit_file"
    administrator daemon-reload 2>/dev/null
  fi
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

# the user's manager lives in the login's XDG_RUNTIME_DIR, not in this private session's.
manager_runtime=${BLINDTEXT_MEDICION_GESTOR:-/run/user/$(id -u)}
administrator() {
  XDG_RUNTIME_DIR="$manager_runtime" systemctl --user "$@"
}

wait_file() { # wait_file ARCHIVO PATRON DECIMAS
  wait_period=0
  until grep -q "$2" "$1" 2>/dev/null; do
    [ "$wait_period" -lt "$3" ] || return 1
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
}

# the first segment with signal that starts after `desde` (monotonic nanoseconds).
first_segment_after() { # first_segment_after DESDE DECIMAS
  wait_period=0
  while [ "$wait_period" -lt "$2" ]; do
    found=$(awk -v desde="$1" '/^tramo / {
        inicio = 0; fin = 0
        for (i = 2; i <= NF; i++) {
          if ($i ~ /^ns_inicio=/) { split($i, a, "="); inicio = a[2] }
          if ($i ~ /^ns_fin=/) { split($i, b, "="); fin = b[2] }
        }
        if (inicio > desde && fin - inicio >= 100000000) { print inicio; exit }
      }' "$output_result.tramos" 2>/dev/null)
    if [ -n "${found:-}" ]; then
      echo "$found"
      return 0
    fi
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
  return 1
}

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null

setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber no fijó el sumidero por omisión" >&2; exit 1; }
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
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell no abrió wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3

fifo_keyboard="$XDG_RUNTIME_DIR/teclado.fifo"
mkfifo "$fifo_keyboard"
export TECLADO_ORDENES="$fifo_keyboard" TECLADO_EVENTOS="$output_result.teclas"
for _ in 1 2 3; do
  rm -f "$XDG_RUNTIME_DIR/teclado-virtual.log"
  setsid python3 "$directory_script/gnome-virtual-keyboard.py" \
    >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
  keyboard=$!
  groups="$groups $keyboard"
  if wait_file "$XDG_RUNTIME_DIR/teclado-virtual.log" '^listo' 300; then
    break
  fi
  kill -TERM "$keyboard" 2>/dev/null
  wait "$keyboard" 2>/dev/null
  keyboard=""
  sleep 1
done
[ -n "$keyboard" ] || { echo "error: no se pudo abrir el teclado virtual" >&2; exit 1; }

: >"$output_result.pasos"
PASO_ARCHIVO="$output_result.pasos" ESCENARIO=texto setsid \
  python3 "$directory_script/test-application-gtk.py" 4 240 >"$output_result.app.log" 2>&1 &
application_layer=$!
groups="$groups $application_layer"
wait_file "$output_result.pasos" 'texto-ventana' 200 || { echo "error: la app no abrió" >&2; exit 1; }

setsid python3 "$directory_script/recording-sink.py" "$output_result.bloques" \
  --tramos "$output_result.tramos" --crudo "$output_result.pcm" --silencio-ms 1 \
  >"$XDG_RUNTIME_DIR/grabador.out" 2>"$XDG_RUNTIME_DIR/grabador.err" &
recorder=$!
groups="$groups $recorder"
wait_file "$XDG_RUNTIME_DIR/grabador.out" '^listo' 150 || {
  echo "error: el grabador no recibió audio del sumidero" >&2
  cat "$XDG_RUNTIME_DIR/grabador.err" >&2
  exit 1
}
sleep 1
kill -USR1 "$keyboard" 2>/dev/null

# A copy of the unit for this run only, with its own program and the environment of this session.
private_binary="$XDG_RUNTIME_DIR/blindtext"
indicator="$XDG_RUNTIME_DIR/panico"
install -m 755 "$binary" "$private_binary" || exit 1
write_unit() {
  while IFS= read -r unit_line; do
    case "$unit_line" in
      ExecStart=*) printf 'ExecStart="%s" --compatibilidad orca\n' "$private_binary" ;;
      '[Service]')
        printf '%s\n' "$unit_line"
        for variable in XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME XDG_STATE_HOME \
          DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR \
          PIPEWIRE_CONFIG_DIR XDG_DATA_DIRS PATH; do
          eval "variable_value=\${$variable:-}"
          # shellcheck disable=SC2154 # the line above gives it its value
          printf 'Environment="%s=%s"\n' "$variable" "$variable_value"
        done
        printf 'Environment="BLINDTEXT_PANICO_PRUEBA=%s"\n' "$indicator"
        ;;
      *) printf '%s\n' "$unit_line" ;;
    esac
  done <"$root/project_data/systemd/blindtext.service"
}
manager_units="$manager_runtime/systemd/user"
mkdir -p "$manager_units" || exit 1
# A name that nobody has, so the unit that is cleaned up at the end is always the one of this run.
measured_unit_file=$(mktemp "$manager_units/blindtext-medicion-XXXXXXXX.service") || {
  measured_unit_file=
  exit 1
}
measured_unit=$(basename -- "$measured_unit_file")
write_unit >"$measured_unit_file" || exit 1
administrator daemon-reload || { echo "error: no hay gestor de systemd para el usuario" >&2; exit 1; }
: >"$output_result.ciclos"
: >"$output_result.notas"

clock() { # reloj: nanosegundos monotónicos, la misma hora que los tramos
  python3 -c 'import time; print(time.monotonic_ns())'
}

start_service() { # start_service ETIQUETA
  desde=$(clock)
  administrator start "$measured_unit" || { echo "error: no arrancó $measured_unit" >&2; exit 1; }
  greeting_state=$(first_segment_after "$desde" 200) || {
    echo "error: el servicio no saludó" >&2
    administrator status "$measured_unit" --no-pager >&2
    exit 1
  }
  echo "$1 listo saludo_ns=$greeting_state" >>"$output_result.notas"
}

# arranque inicial
start_service inicial

cycle=1
while [ "$cycle" -le "$repetitions" ]; do
  pid=$(administrator show -p MainPID --value "$measured_unit")
  wait_period=0
  while { [ "${pid:-0}" -lt 2 ] || [ "$pid" = 1 ]; } && [ "$wait_period" -lt 100 ]; do
    sleep 0.05
    pid=$(administrator show -p MainPID --value "$measured_unit")
    wait_period=$((wait_period + 1))
  done
  [ "${pid:-0}" -ge 2 ] || { echo "error: el servicio no tiene proceso en el ciclo $cycle" >&2; exit 1; }
  prior_state=$(administrator show -p ExecMainExitTimestampMonotonic --value "$measured_unit")
  kill -KILL "$pid" 2>/dev/null
  wait_period=0
  output_ns=""
  while [ "$wait_period" -lt 100 ]; do
    output_us=$(administrator show -p ExecMainExitTimestampMonotonic --value "$measured_unit")
    if [ "${output_us:-0}" -gt 0 ] && [ "$output_us" != "$prior_state" ]; then
      output_ns=$((output_us * 1000))
      break
    fi
    sleep 0.05
    wait_period=$((wait_period + 1))
  done
  [ -n "$output_ns" ] || { echo "error: systemd no informó la salida del ciclo $cycle" >&2; exit 1; }
  greeting_state=$(first_segment_after "$output_ns" 200) || { echo "error: no hubo saludo tras el corte $cycle" >&2; exit 1; }
  echo "sigkill $output_ns $greeting_state $(( (greeting_state - output_ns) / 1000000 ))" >>"$output_result.ciclos"
  cycle=$((cycle + 1))
done

cycle=1
while [ "$cycle" -le "$panics" ]; do
  prior_state=$(administrator show -p ExecMainExitTimestampMonotonic --value "$measured_unit")
  : >"$indicator"
  # this start fails on purpose, so nobody waits for it
  administrator restart --no-block "$measured_unit" || exit 1
  wait_period=0
  output_ns=""
  while [ "$wait_period" -lt 100 ]; do
    output_us=$(administrator show -p ExecMainExitTimestampMonotonic --value "$measured_unit")
    if [ "${output_us:-0}" -gt 0 ] && [ "$output_us" != "$prior_state" ] && [ ! -e "$indicator" ]; then
      output_ns=$((output_us * 1000))
      break
    fi
    sleep 0.05
    wait_period=$((wait_period + 1))
  done
  [ -n "$output_ns" ] || { echo "error: el pánico $cycle no consumió el marcador" >&2; exit 1; }
  greeting_state=$(first_segment_after "$output_ns" 200) || { echo "error: no hubo saludo tras el pánico $cycle" >&2; exit 1; }
  echo "panico $output_ns $greeting_state $(( (greeting_state - output_ns) / 1000000 ))" >>"$output_result.ciclos"
  cycle=$((cycle + 1))
done

# when the service is stopped, the captures are released and the arrow must reach the application.
administrator stop "$measured_unit" || exit 1
sleep 1
before=$(grep -c '^[0-9]* cursor' "$output_result.pasos" 2>/dev/null); before=${before:-0}
# Nobody reads the pipe if the keyboard has ended, so the message has a limit.
released=no
if timeout 5 sh -c 'echo "tecla FF54" >"$1"' tecla "$fifo_keyboard"; then
  sleep 1
fi
after=$(grep -c '^[0-9]* cursor' "$output_result.pasos" 2>/dev/null); after=${after:-0}
[ "$after" -le "$before" ] || released=si
echo "capturas_soltadas=$released cursores_antes=$before cursores_despues=$after" >>"$output_result.notas"

close_child "$recorder" 100 "el grabador" || exit 1
close_child "$application_layer" 100 "la aplicación" || exit 1

python3 - "$output_result.ciclos" "$repetitions" "$panics" <<'PY' || exit 1
import sys

line_count = [text_line.split() for text_line in open(sys.argv[1], encoding="utf-8") if text_line.strip()]
for value_type, requested in zip(("sigkill", "panico"), map(int, sys.argv[2:])):
    input_values = sorted(int(row_entry[3]) for row_entry in line_count if row_entry[0] == value_type)
    if len(input_values) != requested:
        sys.exit(f"error: {value_type}: hay {len(input_values)} ciclos y se pidieron {requested}")
    if not input_values:
        continue
    p50 = input_values[len(input_values) // 2]
    p95 = input_values[min(len(input_values) - 1, round(0.95 * (len(input_values) - 1)))]
    print(f"{value_type}: n={len(input_values)} p50_ms={p50} p95_ms={p95} maximo_ms={input_values[-1]}")
PY

[ "$released" = si ] || {
  echo "error: al detener el lector, la flecha no llegó a la aplicación" >&2
  exit 1
}
echo "listo: ciclos en $output_result.ciclos y notas en $output_result.notas"
