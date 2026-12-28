#!/bin/sh
# End-to-end test of the real reader with GTK4 in a headless GNOME session. Linux only.
#
# uso: scripts/end-to-end-tests.sh [--binario RUTA] [--esperado ARCHIVO] [--salida PREFIJO]
#        [--tecla-lector insert|caps] [--voz espeak|daniela|mixta]
#
# Runs the `atajos` scenario of the test app (say all and cut it off, where am I in the field, in a
# list row and in the checkbox, and quit) against the real reader, with the record of what was said
# turned on by `BLINDTEXT_REGISTRAR_DICHOS` (off in the everyday reader). It compares the sequence
# of phrases, without their cause numbers and without gnome-shell noise, against the versioned
# expected file, and fails with a readable diff if anything changed.
#
# It is not in `scripts/verify_project.sh` because it needs a desktop: it is run on the VM before
# integrating reader changes. The scenario's steps are in scripts/drive-text.py.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
binary="$root/target/release/blindtext"
anticipated=
key_reader=insert
voice=espeak
output_result="$root/target/pruebas/extremo-a-extremo"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --esperado) anticipated=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --tecla-lector) key_reader=$2; shift 2 ;;
    --voz) voice=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

case "$key_reader" in insert) suffix= ;; caps) suffix=-caps ;; *) echo "error: --tecla-lector pide insert o caps" >&2; exit 2 ;; esac
[ -n "$anticipated" ] || anticipated="$root/docs/pruebas/extremo-a-extremo-lector$suffix.esperado"
[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
[ -f "$anticipated" ] || { echo "error: falta el archivo esperado $anticipated" >&2; exit 2; }
mkdir -p "$(dirname -- "$output_result")" || exit 2

# The real reader dumps what it said on close when this variable is set.
BLINDTEXT_REGISTRAR_DICHOS="$output_result.dichos"
export BLINDTEXT_REGISTRAR_DICHOS
# Mutter's RemoteDesktop session sometimes fails on the VM: that is the environment, not the test.
# When the virtual keyboard does not open, the run is repeated; the comparison is not touched.
run_ok=0
attempt=1
while [ "$attempt" -le 4 ]; do
  # What an earlier run left would be taken for this one.
  rm -f -- "$output_result.dichos" "$output_result.estado" || exit 1
  if flock -o "$HOME/verificar.cerrojo" "$directory_script/measure-text.sh" \
      --salida "$output_result" --comando lector --modo atajos --intervalo-ms 3500 \
      --binario "$binary" --tecla-lector "$key_reader" --voz "$voice" >"$output_result.corrida" 2>&1; then
    run_ok=1
    break
  fi
  if grep -q 'no se pudo abrir el teclado virtual' "$output_result.corrida" 2>/dev/null; then
    echo "aviso: el teclado virtual no abrió; se repite la corrida (intento $attempt)" >&2
    attempt=$((attempt + 1))
    sleep 2
    continue
  fi
  break
done
[ "$run_ok" -eq 1 ] || {
  echo "error: la corrida del lector falló; mirá $output_result.corrida" >&2
  tail -5 "$output_result.corrida" >&2
  exit 1
}
[ "$(cat "$output_result.estado" 2>/dev/null)" = 0 ] || {
  echo "error: el lector no cerró bien; su código quedó en $output_result.estado" >&2
  exit 1
}
# With the reader closed, the last arrow has to move the cursor of the application.
awk '$2 == "tecla-despues-de-salir" { sent = 1 } sent && $2 == "cursor" { moved = 1 } END { exit !moved }' \
  "$output_result.pasos" || {
  echo "error: la tecla de después de cerrar el lector no llegó a la aplicación" >&2
  exit 1
}
[ -f "$output_result.dichos" ] || { echo "error: el lector no dejó el registro de lo dicho" >&2; exit 1; }

# Without the cause numbers, without the desktop noise (gnome-shell's Main stage) and without the
# audio notice, which depends on the machine. Without `uniq`: a repeated announcement is a defect
# the user hears, and the test has to see it. Only the first one may come again: while a window
# opens, the focus goes through its frame, and what that cut before it could sound is said again
cut -f2- "$output_result.dichos" | grep -Ev '^(Main stage, ventana|Aviso: el audio no tiene tiempo real; .*)$' |
  awk 'NR == 1 { first = $0 } $0 != first { moved = 1 } NR == 1 || moved' >"$output_result.obtenido"

if diff -u "$anticipated" "$output_result.obtenido" >"$output_result.diff"; then
  echo "listo: lo dicho coincide con $anticipated ($(wc -l <"$output_result.obtenido") frases)"
  exit 0
fi
echo "error: lo dicho no coincide con el esperado; el diff quedó en $output_result.diff" >&2
cat "$output_result.diff" >&2
exit 1
