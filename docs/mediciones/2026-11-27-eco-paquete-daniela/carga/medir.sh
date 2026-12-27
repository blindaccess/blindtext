set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
carga=
limpiar() {
    if test -n "$carga"; then kill -TERM "$carga" 2>/dev/null || true; wait "$carga" 2>/dev/null || true; fi
    cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"
}
trap limpiar EXIT
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -36 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
paquete="$HOME/blindtext-1127-paquete-final.8hUzcirf/paquete"
yes >/dev/null &
carga=$!
getconf CLK_TCK >"$d/ticks.txt"
cat "/proc/$carga/stat" >"$d/carga-inicio.stat"
for serie in base-a paquete-a paquete-b base-b; do
    kill -0 "$carga"
    p="$d/eco-$serie"
    opciones="--voz daniela --onnxruntime $ort --voces $voz"
    if [[ "$serie" == paquete-* ]]; then opciones="$opciones --paquete-daniela $paquete"; fi
    timeout 85 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
      --salida "$p" --escenario eco --eventos 12 --tecleo-ms 83 --opciones "$opciones" >"$p.log" 2>&1 ||
      { tail -25 "$p.log"; exit 1; }
    printf '%s\n' "$serie"
    grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
    grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
done
cat "/proc/$carga/stat" >"$d/carga-fin.stat"
