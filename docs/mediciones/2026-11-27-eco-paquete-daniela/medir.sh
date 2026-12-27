set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
export BLINDTEXT_ORT="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
export BLINDTEXT_VOZ="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
export BLINDTEXT_PAQUETE_PRUEBA="$HOME/blindtext-1127-paquete-final.8hUzcirf/paquete"
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
git init -q
git add --all
git -c user.name=Blindtext -c user.email=pruebas@localhost commit -qm 'Fuentes candidatas de los clips'
archivo=crates/infraestructura_voz/tests/piper_motor_real.rs
cp "$archivo" "$d/original.rs"
python3 -B - "$d" <<'PY'
from pathlib import Path
import sys
p = Path("crates/infraestructura_voz/tests/piper_motor_real.rs")
t = p.read_text()
ancla = "} // fin de linux\n"
assert t.count(ancla) == 1
p.write_text(t.replace(ancla, (Path(sys.argv[1]) / "sonda.rs").read_text() + ancla))
PY
cargo test --offline --locked -p infraestructura_voz --test piper_motor_real paquete_real_publica_el_clip_y_descarta_pcm_anterior_al_cortar -- --nocapture >"$d/pcm-real.log" 2>&1 || { tail -45 "$d/pcm-real.log"; exit 1; }
grep -E 'Clips exactos|test result' "$d/pcm-real.log"
cp "$d/original.rs" "$archivo"
git diff --exit-code
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -40 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
for serie in base-a paquete-a paquete-b base-b; do
    p="$d/eco-$serie"
    opciones="--voz daniela --onnxruntime $BLINDTEXT_ORT --voces $BLINDTEXT_VOZ"
    if [[ "$serie" == paquete-* ]]; then opciones="$opciones --paquete-daniela $BLINDTEXT_PAQUETE_PRUEBA"; fi
    timeout 90 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
        --salida "$p" --escenario eco --eventos 12 --tecleo-ms 83 --opciones "$opciones" >"$p.log" 2>&1 || { tail -25 "$p.log"; exit 1; }
    printf '%s\n' "$serie"
    grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
    grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
    grep '^resumen ' "$p.bloques"
done
scripts/verificar.sh --json >"$d/verificacion.json" 2>"$d/verificacion.stderr" || { cat "$d/verificacion.json"; exit 1; }
python3 -B scripts/evidencia_linux.py emitir --salida "$d/evidencia-linux.json" <"$d/verificacion.json"
