#!/bin/bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH" NO_COLOR=1 CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
cd "$HOME/blindtext-f19013-1205.5zWEau/codigo"
tanda=$1
trap 'scripts/limpiar.sh --detalle > "$tanda/limpieza.log" 2>&1' EXIT
python3 scripts/evidencia_linux.py verificar ../verificacion-linux.json > "$tanda/arbol.log"
cargo build -p arranque > "$tanda/compilar.log" 2>&1
lab="$tanda/laboratorio"
mkdir "$lab"
for archivo in "$PWD"/scripts/*; do ln -s "$archivo" "$lab/"; done
rm "$lab/pruebas-hablar-foco.sh"
python3 - "$PWD/scripts/pruebas-hablar-foco.sh" "$lab" <<'PY'
from pathlib import Path
import sys
archivo, laboratorio = map(Path, sys.argv[1:])
guion = archivo.read_text()
marca = 'setsid gnome-shell --headless --wayland --virtual-monitor'
assert guion.count(marca) == 1
guion = guion.replace(marca, 'setsid gnome-shell --headless --wayland ${BLINDTEXT_PRUEBA_NO_X11:+--no-x11} --virtual-monitor')
original = '  [ "$esperado" -lt 400 ] || { echo "error: no se pudo abrir el teclado virtual" >&2; cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2; exit 1; }'
assert guion.count(original) == 1
guion = guion.replace(original, '''  if ! kill -0 "$teclado" 2>/dev/null || [ "$esperado" -ge 400 ]; then
    echo "error: no se pudo abrir el teclado virtual" >&2
    cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2
    cat "$XDG_RUNTIME_DIR/gnome-shell.log" >&2
    exit 1
  fi''')
destino = laboratorio / archivo.name
destino.write_text(guion)
destino.chmod(0o755)
PY
binario="$PWD/target/debug/blindtext"
estado=0
mkdir "$tanda/control"
for modo in inmediato confirmado; do
  SOLO_ENTRADA=1 ECO_TECLAS=24 timeout -k 10s 65s "$lab/pruebas-hablar-foco.sh" \
    --eventos 300 --segundos 9 --teclear-ms 1500 --opciones "--eco $modo" \
    --salida "$tanda/control/$modo.txt" --binario "$binario" > "$tanda/control/$modo.guion" 2>&1 || estado=1
done
echo "control=$estado"
if [ "$estado" -eq 0 ]; then
  timeout -k 10s 420s "$lab/pruebas-eco.sh" --binario "$binario" --directorio "$tanda/original" > "$tanda/original.log" 2>&1 && exit 0
fi
BLINDTEXT_PRUEBA_NO_X11=1 timeout -k 10s 420s "$lab/pruebas-eco.sh" \
  --binario "$binario" --directorio "$tanda/wayland" > "$tanda/wayland.log" 2>&1
