set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/$1"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target-$1" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
g="$voz/transmision/es_AR-daniela-high"
paquete="$HOME/blindtext-1127-paquete-final.8hUzcirf/paquete"
cargo build --offline --locked --release -p infraestructura_voz --example blindtext-sonda-corte-activo >"$d/$1-build.log" 2>&1 || { tail -60 "$d/$1-build.log"; exit 1; }
for tono in 100 125; do
    echo "tono=$tono"
    timeout 180 "$CARGO_TARGET_DIR/release/examples/blindtext-sonda-corte-activo" \
        "$ort" "$voz/es_AR-daniela-high.onnx.json" "$g.encoder.onnx" "$g.decoder.onnx" \
        "$paquete" "$d/$1-salida" "$tono" 100 100 "${@:2}"
done 2>&1 | tee "$d/$1-corte.log"
