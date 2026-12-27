set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
cargo build --offline --locked --release -p infraestructura_voz --example banco_piper >"$d/compilar.log" 2>&1 || { tail -50 "$d/compilar.log"; exit 1; }
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
g="$voz/transmision/es_AR-daniela-high"
json="$d/voz-sin-ruido.json"
python3 - "$voz/es_AR-daniela-high.onnx.json" "$json" <<'PY'
from pathlib import Path
import json
import sys
src, dest = map(Path, sys.argv[1:])
config = json.loads(src.read_text())
config["inference"]["noise_scale"] = config["inference"]["noise_w"] = 0
dest.write_text(json.dumps(config, sort_keys=True))
PY
sha256sum "$ort" "$json" "$g.encoder.onnx" "$g.decoder.onnx" >"$d/entradas.sha256"
{
    uname -sr
    getconf CLK_TCK
    ps -p $$ -o ni=
    lscpu | awk '/Model name:|CPU\(s\):/'
    printf 'Contadores de energía expuestos: '
    find /sys/class/powercap -name energy_uj -print 2>/dev/null | wc -l
} >"$d/entorno.txt"
"$CARGO_TARGET_DIR/release/examples/banco_piper" "$ort" "$json" "$g.encoder.onnx" "$g.decoder.onnx" 1 --perfil 2,10,16,128,16 >"$d/reposo.csv"
