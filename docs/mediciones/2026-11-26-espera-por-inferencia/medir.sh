set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export CARGO_TARGET_DIR="$d/target" PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
grafo="$voz/transmision/es_AR-daniela-high"
test -r "$ort"
python3 - "$voz/es_AR-daniela-high.onnx.json" "$d/voz-sin-ruido.json" <<'PY'
from pathlib import Path
import json
import sys
config = json.loads(Path(sys.argv[1]).read_text())
config['inference']['noise_scale'] = config['inference']['noise_w'] = 0
Path(sys.argv[2]).write_text(json.dumps(config))
PY
getconf CLK_TCK >"$d/ticks.txt"
sha256sum "$ort" "$grafo.encoder.onnx" "$grafo.decoder.onnx" "$d/voz-sin-ruido.json" >"$d/entradas.sha256"
cargo build --locked --offline --release -p infraestructura_voz --example banco_piper >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
for prueba in 1-global 2-dedicado 3-dedicado-corta 4-global-inactivo 5-global-inactivo 6-dedicado-corta 7-dedicado 8-global; do
  unset BLINDTEXT_SONDA_DEDICADO BLINDTEXT_SONDA_CORTAR_ESPERA
  opciones=()
  case "${prueba#*-}" in
    dedicado) export BLINDTEXT_SONDA_DEDICADO=1 ;;
    dedicado-corta) export BLINDTEXT_SONDA_DEDICADO=1 BLINDTEXT_SONDA_CORTAR_ESPERA=1 ;;
    global-inactivo) opciones=(--sin-espera-activa) ;;
  esac
  printf '%s\n' "$prueba"
  "$CARGO_TARGET_DIR/release/examples/banco_piper" "$ort" "$d/voz-sin-ruido.json" \
    "$grafo.encoder.onnx" "$grafo.decoder.onnx" 2 --perfil 2,16,32,128,16 "${opciones[@]}" >"$d/$prueba.csv" 2>"$d/$prueba.cpu"
done
