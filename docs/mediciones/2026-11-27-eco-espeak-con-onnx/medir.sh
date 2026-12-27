set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trabajador=
parar() {
    if test -n "$trabajador"; then
        kill "$trabajador" 2>/dev/null || true
        wait "$trabajador" 2>/dev/null || true
        trabajador=
    fi
}
limpiar() {
    parar
    cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1
    test ! -e "$CARGO_TARGET_DIR"
}
trap limpiar EXIT
cargo build --locked --offline --release -p arranque -p infraestructura_voz \
    --bin blindtext --example banco_piper >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
g="$voz/transmision/es_AR-daniela-high"
getconf CLK_TCK >"$d/ticks.txt"
for prueba in control-1 carga-1 carga-2 control-2; do
  echo "$prueba"
  p="$d/$prueba"
  case "$prueba" in
    carga-*)
      "$CARGO_TARGET_DIR/release/examples/banco_piper" "$ort" "$voz/es_AR-daniela-high.onnx.json" \
        "$g.encoder.onnx" "$g.decoder.onnx" 35 --perfil 2,16,32,128,16 >"$p.banco.csv" 2>"$p.banco.log" &
      trabajador=$!
      sleep 2
      cat "/proc/$trabajador/stat" >"$p.stat-inicio"
      ;;
  esac
  if timeout 95 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$CARGO_TARGET_DIR/release/blindtext" \
    --salida "$p" --escenario eco --eventos 12 --tecleo-ms 83 --opciones "--voz espeak" >"$p.log" 2>&1; then
      grep -Fx 'motor_voz: nombre=espeak' "$p.interno"
      grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
  else
    tail -10 "$p.log"
  fi
  if test -n "$trabajador"; then
    cat "/proc/$trabajador/stat" >"$p.stat-fin" || echo "banco terminó antes de verificar solapamiento"
    parar
  fi
done
