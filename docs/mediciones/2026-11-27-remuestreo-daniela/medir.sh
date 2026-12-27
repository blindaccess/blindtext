set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
cargo build --locked --offline --release -p pruebas_extremo_a_extremo --example piper_salida_nula >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
pw="$HOME/.local/opt/blindtext-pipewire-1.6.11"
export PATH="$pw/bin:$PATH" LD_LIBRARY_PATH="$pw/lib" SPA_PLUGIN_DIR="$pw/lib/spa-0.2"
export PIPEWIRE_MODULE_DIR="$pw/lib/pipewire-0.3" PIPEWIRE_CONFIG_DIR="$pw/share/pipewire"
cat >"$d/capturar.sh" <<'INNER'
set -euo pipefail
d=$1
p=$2
frase=$3
wp=
grab=
limpiar() {
  if test -n "$grab"; then kill -TERM "$grab" 2>/dev/null || true; wait "$grab" 2>/dev/null || true; fi
  if test -n "$wp"; then kill -TERM "$wp" 2>/dev/null || true; wait "$wp" 2>/dev/null || true; fi
}
trap limpiar EXIT
wireplumber >"$p.wireplumber" 2>&1 &
wp=$!
python3 -B scripts/grabador-sumidero.py "$p.bloques" --tramos "$p.tramos" --crudo "$p.pcm" \
  --silencio-ms 1 --cierre-estricto >"$p.grabador" 2>"$p.grabador.stderr" &
grab=$!
for intento in $(seq 1 100); do
  if grep -qx listo "$p.grabador"; then break; fi
  kill -0 "$grab"
  sleep 0.1
done
grep -qx listo "$p.grabador"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
g="$voz/transmision/es_AR-daniela-high"
timeout --foreground -k 3s 95s "$CARGO_TARGET_DIR/release/examples/piper_salida_nula" \
  "$HOME/ort-1.31.1/libonnxruntime.so.1.31.1" "$d/voz-sin-ruido.json" "$g.encoder.onnx" "$g.decoder.onnx" \
  "$frase" >"$p.sonda" 2>"$p.sonda.stderr" || { tail -15 "$p.sonda.stderr"; exit 1; }
sleep 1
kill -TERM "$grab"
wait "$grab" || cat "$p.grabador.stderr"
grab=
grep '^piper_salida_nula ' "$p.sonda"
grep '^resumen ' "$p.bloques"
INNER
python3 - "$HOME/.local/share/blindtext/voces/es_AR-daniela-high/es_AR-daniela-high.onnx.json" "$d/voz-sin-ruido.json" <<'PY'
from pathlib import Path
import json,sys
c=json.loads(Path(sys.argv[1]).read_text())
c["inference"]["noise_scale"]=c["inference"]["noise_w"]=0
Path(sys.argv[2]).write_text(json.dumps(c))
PY
frase='La ventana está abierta, el correo llegó esta mañana y los documentos están listos para leer.'
for vuelta in 1 2 3; do
    echo "$vuelta"
    scripts/audio-nulo.sh -- bash "$d/capturar.sh" "$d" "$d/diag-$vuelta" "$frase" >"$d/diag-$vuelta.log" 2>&1 || { tail -20 "$d/diag-$vuelta.log"; exit 1; }
    tail -3 "$d/diag-$vuelta.log"
done
