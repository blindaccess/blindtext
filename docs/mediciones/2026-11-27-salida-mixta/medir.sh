set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza-pipewire.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
python3 -B - "$d" <<'PY'
from pathlib import Path
import sys
d = Path(sys.argv[1])
p = Path("crates/pruebas_extremo_a_extremo/examples/dueno_laboratorio.rs")
original = d / "dueno-sin-pipewire.rs"
if not original.exists():
    original.write_bytes(p.read_bytes())
s = original.read_text()
entrada = "mod linux {\n"
llamada = "        probar_corte_y_audio(&mut dueno)?;\n"
assert s.count(entrada) == s.count(llamada) == 1
ruta = d / "blindtext-dueno-pipewire.rs"
s = s.replace(entrada, entrada + f'    #[path = "{ruta}"]\n    mod salida_pipewire;\n')
s = s.replace(llamada, llamada + "        salida_pipewire::probar(&mut dueno)?;\n")
p.write_text(s)
PY
cargo build --locked --offline --release -p pruebas_extremo_a_extremo --example dueno_laboratorio >"$d/compilar-pipewire.log" 2>&1 ||
    { tail -45 "$d/compilar-pipewire.log"; exit 1; }
pw="$HOME/.local/opt/blindtext-pipewire-1.6.11"
export PATH="$pw/bin:$PATH" LD_LIBRARY_PATH="$pw/lib" SPA_PLUGIN_DIR="$pw/lib/spa-0.2"
export PIPEWIRE_MODULE_DIR="$pw/lib/pipewire-0.3" PIPEWIRE_CONFIG_DIR="$pw/share/pipewire"
cat >"$d/monitor.sh" <<'MONITOR'
set -euo pipefail
d=$1
wp=
grab=
limpiar() {
    if test -n "$grab"; then kill -TERM "$grab" 2>/dev/null || true; wait "$grab" 2>/dev/null || true; fi
    if test -n "$wp"; then kill -TERM "$wp" 2>/dev/null || true; wait "$wp" 2>/dev/null || true; fi
}
trap limpiar EXIT
wireplumber >"$d/wireplumber.log" 2>&1 &
wp=$!
python3 -B scripts/grabador-sumidero.py "$d/mixto.bloques" --tramos "$d/mixto.tramos" --crudo "$d/mixto.pcm"   --silencio-ms 70 >"$d/grabador.log" 2>"$d/grabador.stderr" &
grab=$!
for intento in $(seq 1 100); do
    if grep -qx listo "$d/grabador.log"; then break; fi
    kill -0 "$grab"
    sleep 0.1
done
grep -qx listo "$d/grabador.log"
timeout --foreground -k 6s 130s "$CARGO_TARGET_DIR/release/examples/dueno_laboratorio"   "$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"   "$HOME/.local/share/blindtext/voces/es_AR-daniela-high" >"$d/dueno-pipewire.log" 2>&1 ||
    { tail -40 "$d/dueno-pipewire.log"; exit 1; }
sleep 1
kill -TERM "$grab"
wait "$grab"
grab=
grep '^resumen ' "$d/mixto.bloques"
grep -E '^(inicio|salida común|corte antes|mezcla_pw|pipewire)' "$d/dueno-pipewire.log"
MONITOR
scripts/audio-nulo.sh -- bash "$d/monitor.sh" "$d"
python3 -B - "$d" <<'PY'
from array import array
from hashlib import sha256
from math import isfinite
from pathlib import Path
import sys
p = Path(sys.argv[1])
pcm = (p / "mixto.pcm").read_bytes()
assert len(pcm) > 0 and len(pcm) % 8 == 0
v = array("f", pcm)
if sys.byteorder != "little":
    v.byteswap()
assert all(map(isfinite, v)) and any(v)
print(f"Monitor a 48000 Hz: {len(v)//2} cuadros estéreo finitos y con señal; SHA-256 {sha256(pcm).hexdigest()}.")
PY
