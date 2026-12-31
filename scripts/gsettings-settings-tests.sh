#!/bin/sh
# Real test of `blindtext diagnostico ajustes` (f04.005, f04.006) in a disposable session. Linux
# only. It uses its own session bus and its own dconf (XDG_CONFIG_HOME inside the temporary folder),
# so it does not touch the user's settings; at the end it compares the user's real dconf file before
# and after and fails if it changed.
#
# Usage: scripts/gsettings-settings-tests.sh [--binario RUTA] [--prefijo-atspi DIR] with
# --prefijo-atspi it uses the at-spi installed there (lib and share) instead of the system one.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
binary=
name_prefix=
internal=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --prefijo-atspi) name_prefix=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done
[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")

if [ "$internal" -eq 0 ]; then
  real="${XDG_CONFIG_HOME:-$HOME/.config}/dconf/user"
  before=$(sha256sum "$real" 2>/dev/null | cut -d' ' -f1)
  base=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-ajustes.XXXXXXXX") || exit 2
  chmod 700 "$base"; mkdir "$base/runtime" "$base/etc" && chmod 700 "$base/runtime"
  if [ -n "$name_prefix" ]; then
    export LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export XDG_DATA_DIRS="$name_prefix/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
    export PREFIX_ATSPI="$name_prefix"
  fi
  # dconf-service is activated by the bus and inherits THIS environment: if XDG_CONFIG_HOME were set
  # only inside the session, the writes would fall into the user's real dconf.
  mkdir "$base/config" "$base/cache"
  env -u DISPLAY XDG_RUNTIME_DIR="$base/runtime" BASE="$base" XDG_CONFIG_HOME="$base/config" \
    XDG_CACHE_HOME="$base/cache" GSETTINGS_BACKEND=dconf \
    timeout 120 dbus-run-session -- "$0" --interno --binario "$binary"
  current_status=$?
  rm -rf "$base"
  after=$(sha256sum "$real" 2>/dev/null | cut -d' ' -f1)
  if [ "$before" = "$after" ]; then
    echo "ok: el dconf real del usuario no cambió ($real)"
  else
    echo "FALLO: el dconf real del usuario cambió" >&2
    current_status=1
  fi
  exit "$current_status"
fi

# From here it runs inside dbus-run-session, with everything in the temporary folder.
failures=0
require() { # exigir "descripción" "esperado" "obtenido"
  if [ "$2" = "$3" ]; then echo "ok: $1"; else echo "FALLO: $1 (esperado '$2', obtenido '$3')"; failures=$((failures + 1)); fi
}
# shellcheck disable=SC2153 # the first part of this script gives BASE to this one
export XDG_CONFIG_HOME="$BASE/config" XDG_CACHE_HOME="$BASE/cache" GSETTINGS_BACKEND=dconf
mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
without_orca="$BASE/etc"          # sin entradas de autoarranque
with_orca="$BASE/sistema"      # entrada de orca como la de debian
mkdir -p "$with_orca/autostart"
cat > "$with_orca/autostart/orca-autostart.desktop" <<'FIN'
[Desktop Entry]
Type=Application
Exec=orca
AutostartCondition=GSettings org.gnome.desktop.a11y.applications screen-reader-enabled
FIN
T="org.gnome.desktop.interface toolkit-accessibility"
L="org.gnome.desktop.a11y.applications screen-reader-enabled"
# The value of a schema and its key, which come together in one word.
input_value() { gsettings get "${1% *}" "${1#* }" 2>/dev/null; }
bt() { dirs=$1; shift; XDG_CONFIG_DIRS="$dirs" "$binary" diagnostico ajustes "$@" 2>&1; }

echo "--- 1. solo lectura"
output_result=$(bt "$without_orca")
require "el diagnóstico terminó bien" 0 "$?"
echo "$output_result"
require "sin opciones no escribe" "false false" "$(input_value "$T") $(input_value "$L")"

echo "--- 2. escribe las dos y restaura"
output_result=$(bt "$without_orca" --toolkit --lector --segundos 1)
require "el diagnóstico terminó bien" 0 "$?"
echo "$output_result"
echo "$output_result" | grep -q 'etapa=durante esquema=org.gnome.desktop.interface clave=toolkit-accessibility valor=si' && r=si || r=no
require "durante: toolkit en verdadero" si "$r"
echo "$output_result" | grep -q 'etapa=durante .*clave=screen-reader-enabled valor=si' && r=si || r=no
require "durante: lector en verdadero" si "$r"
require "después: las dos restauradas" "false false" "$(input_value "$T") $(input_value "$L")"

echo "--- 3. orca con autoarranque: el lector se omite, toolkit sí"
output_result=$(bt "$with_orca" --toolkit --lector --segundos 0)
require "el diagnóstico terminó bien" 0 "$?"
echo "$output_result"
echo "$output_result" | grep -q 'ajuste_omitido: clave=screen-reader-enabled motivo=orca_se_lanzaria' && r=si || r=no
require "omitido por orca" si "$r"
require "restauradas" "false false" "$(input_value "$T") $(input_value "$L")"

echo "--- 4. con --aun-con-orca y --conservar se escribe y queda"
output_result=$(bt "$with_orca" --lector --aun-con-orca --conservar)
require "el diagnóstico terminó bien" 0 "$?"
echo "$output_result"
require "lector conservado" true "$(input_value "$L")"
gsettings set "${L% *}" "${L#* }" false

echo "--- 5. la entrada del usuario con Hidden=true tapa a la del sistema"
mkdir -p "$XDG_CONFIG_HOME/autostart"
printf '[Desktop Entry]\nHidden=true\n' > "$XDG_CONFIG_HOME/autostart/orca-autostart.desktop"
output_result=$(bt "$with_orca" --lector --segundos 0)
require "el diagnóstico terminó bien" 0 "$?"
echo "$output_result"
echo "$output_result" | grep -q 'ajuste_cambio: clave=screen-reader-enabled' && r=si || r=no
require "escrito porque orca está oculto" si "$r"
require "restaurado" false "$(input_value "$L")"

echo "--- 6. qué lee at-spi-bus-launcher (versión instalada)"
launcher=/usr/libexec/at-spi-bus-launcher
[ -n "${PREFIX_ATSPI:-}" ] && [ -x "$PREFIX_ATSPI/libexec/at-spi-bus-launcher" ] && launcher="$PREFIX_ATSPI/libexec/at-spi-bus-launcher"
echo "lanzador: $launcher"
"$launcher" --launch-immediately >"$BASE/lanzador.log" 2>&1 &
pid_launcher=$!
waits=0
until busctl --user get-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled >/dev/null 2>&1 ||
  [ "$waits" -ge 50 ]; do
  sleep 0.1
  waits=$((waits + 1))
done
state_a11y() { busctl --user get-property org.a11y.Bus /org/a11y/bus org.a11y.Status "$1" 2>&1; }
# Print both switches of AT-SPI. An answer that is not one of the two values is a failure.
observe_a11y() { # MOMENT
  enabled=$(state_a11y IsEnabled) reader=$(state_a11y ScreenReaderEnabled)
  echo "$1: IsEnabled=$enabled ScreenReaderEnabled=$reader"
  for answer in "$enabled" "$reader"; do
    case "$answer" in "b true" | "b false") r=si ;; *) r=no ;; esac
    require "$1: AT-SPI contestó" si "$r"
  done
}
# Wait until a key of the settings has a value, for five seconds at most.
wait_value() { # KEY VALUE
  waits=0
  until [ "$(input_value "$1")" = "$2" ] || [ "$waits" -ge 50 ]; do sleep 0.1; waits=$((waits + 1)); done
  require "la clave cambió a tiempo" "$2" "$(input_value "$1")"
}
observe_a11y "inicio"
"$binary" diagnostico ajustes --toolkit --segundos 3 >"$BASE/t.log" 2>&1 &
pid_t=$!
wait_value "$T" true
sleep 0.5
observe_a11y "con toolkit-accessibility en verdadero"
wait "$pid_t"
require "el diagnóstico del paso 6 terminó bien" 0 "$?"
sleep 1
observe_a11y "restaurado"
XDG_CONFIG_DIRS="$without_orca" "$binary" diagnostico ajustes --lector --segundos 3 >"$BASE/l.log" 2>&1 &
pid_l=$!
wait_value "$L" true
sleep 0.5
observe_a11y "con screen-reader-enabled en verdadero"
wait "$pid_l"
require "el diagnóstico del paso 6 terminó bien" 0 "$?"
sleep 1
observe_a11y "restaurado"
kill "$pid_launcher" 2>/dev/null
require "al final las dos claves de la sesión valen falso" "false false" "$(input_value "$T") $(input_value "$L")"

echo "resultado: $failures fallos"
exit "$failures"
