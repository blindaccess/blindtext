set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
git apply --check "$d/visor.patch"
git apply "$d/visor.patch"
cargo test --offline --locked -p infraestructura_voz --lib visor >"$d/visor.log" 2>&1 || { tail -30 "$d/visor.log"; exit 1; }
tail -5 "$d/visor.log"
cargo build --locked --offline --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
for caso in eco:base-1 eco:visor-1 eco:visor-2 eco:base-2 corte:visor-1 corte:base-1; do
  e=${caso%:*}
  serie=${caso#*:}
  modo=${serie%-*}
  unset BLINDTEXT_SONDA_CANCELAR_ONNX
  if test "$modo" = visor; then export BLINDTEXT_SONDA_CANCELAR_ONNX=1; fi
  p="$d/$e-$serie"
  extras=(--tecleo-ms 83)
  if test "$e" = corte; then extras=(--intervalo-ms 2200 --tecla-corte 0x61); fi
  printf '%s\n' "$caso"
  timeout 95 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$CARGO_TARGET_DIR/release/blindtext" \
    --salida "$p" --escenario "$e" --eventos 12 "${extras[@]}" \
    --opciones "--voz daniela --onnxruntime $ort --voces $voz" >"$p.log" 2>&1 || { tail -10 "$p.log"; continue; }
  grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
  grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
  grep -c '^sonda_cancelar_onnx: pedido de corte: Ok' "$p.errores" || true
done
