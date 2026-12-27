set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
g="$voz/transmision/es_AR-daniela-high"
json="$d/voz-sin-ruido.json"
paquete="${1:?Indicar la ruta absoluta del paquete Daniela}"
python3 - "$voz/es_AR-daniela-high.onnx.json" "$json" <<'PY'
from pathlib import Path
import json
import sys
src, dest = map(Path, sys.argv[1:])
config = json.loads(src.read_text())
config["inference"]["noise_scale"] = config["inference"]["noise_w"] = 0
dest.write_text(json.dumps(config, sort_keys=True))
PY
sha256sum "$ort" "$json" "$g.encoder.onnx" "$g.decoder.onnx" > "$d/entradas.sha256"
dpkg-query -W librubberband2 > "$d/biblioteca.txt"
cargo build --offline --locked --release -p infraestructura_voz --example blindtext-sonda-tono >"$d/compilar.log" 2>&1 || { tail -60 "$d/compilar.log"; exit 1; }
for porcentaje in 100 125 80; do
    timeout 180s "$CARGO_TARGET_DIR/release/examples/blindtext-sonda-tono" "$ort" "$json" "$g.encoder.onnx" "$g.decoder.onnx" "$paquete" "$d/pcm" "$porcentaje"
done 2>&1 | tee "$d/tono.log"
