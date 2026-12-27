set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
git apply --check "$d/sonda.patch"
git apply "$d/sonda.patch"
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -35 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
mkdir "$d/voz"
ln -s "$voz/transmision" "$d/voz/transmision"
python3 -B - "$voz" "$d/voz" <<'PY'
import json
from pathlib import Path
import sys

nombre = "es_AR-daniela-high.onnx.json"
config = json.loads((Path(sys.argv[1]) / nombre).read_text())
config["inference"]["noise_scale"] = config["inference"]["noise_w"] = 0
(Path(sys.argv[2]) / nombre).write_text(json.dumps(config))
PY
sha256sum "$exe" "$d/voz/es_AR-daniela-high.onnx.json" > "$d/entradas.sha256"
export BLINDTEXT_TRAZA_TRAMOS=1
for nombre in base-a 2-a 4-a 8-a 8-b 4-b 2-b base-b; do
    perfil=${nombre%-*}
    unset BLINDTEXT_SONDA_TRAMOS
    if test "$perfil" != base; then export BLINDTEXT_SONDA_TRAMOS="$perfil,32"; fi
    p="$d/corte-$nombre"
    printf '%s\n' "$nombre"
    if timeout 85 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
        --salida "$p" --escenario corte --eventos 8 --intervalo-ms 2600 --tecla-corte 0x61 \
        --opciones "--voz daniela --onnxruntime $ort --voces $d/voz --hilos-daniela 2" >"$p.log" 2>&1; then
        grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
        grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
        grep -c '^sonda_tramo ' "$p.errores"
        grep -m1 '^resumen ' "$p.bloques"
    else
        tail -15 "$p.log"
    fi
done
