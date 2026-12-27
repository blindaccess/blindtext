set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
export BLINDTEXT_ORT="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
export BLINDTEXT_VOZ="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
carga=
restaurar() {
    if test -n "$carga"; then kill -TERM "$carga" 2>/dev/null || true; wait "$carga" 2>/dev/null || true; fi
    cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"
}
trap restaurar EXIT
git init -q
git add --all
git -c user.name=Blindtext -c user.email=pruebas@localhost commit -qm 'Fuentes candidatas de la opción de hilos'
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -35 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
"$exe" diagnostico hablar-foco --help | grep -F -- --hilos-daniela
sha256sum "$exe" > "$d/binario.sha256"
cp scripts/medir-externo-foco.sh "$d/externo-orig.sh"
python3 - <<'PY'
from pathlib import Path
ruta = Path("scripts/medir-externo-foco.sh")
texto = ruta.read_text()
comienzo = texto.index('cpu_ticks=$(ticks_proceso "$lector")')
fin = texto.index('if [ "$sujeto" = orca ]; then', comienzo)
muestra = texto[comienzo:fin]
texto = texto[:comienzo] + texto[fin:]
ancla = 'wait "$aplicacion"\nsleep 2\nestado=0'
assert texto.count(ancla) == 1
ruta.write_text(texto.replace(ancla, 'wait "$aplicacion"\n' + muestra + 'sleep 2\nestado=0'))
PY
{
    uname -sr
    lscpu | grep -E '^CPU\(s\):|^Model name:'
    cat /proc/self/cgroup
    grep Cpus_allowed_list /proc/self/status
    getconf CLK_TCK
} >"$d/cpu.txt"
for entorno in base carga; do
    if test "$entorno" = carga; then
        timeout 620s yes > /dev/null &
        carga=$!
    fi
    for nombre in 1-a 2-a 3-a 4-a 4-b 3-b 2-b 1-b; do
        if test "$entorno" = carga; then kill -0 "$carga"; fi
        hilos=${nombre%-*}
        p="$d/$entorno/hilos-$nombre"
        mkdir -p "$d/$entorno"
        printf '%s %s\n' "$entorno" "$nombre"
        if timeout 70 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
            --salida "$p" --escenario foco --eventos 6 --intervalo-ms 1800 \
            --opciones "--voz daniela --onnxruntime $BLINDTEXT_ORT --voces $BLINDTEXT_VOZ --hilos-daniela $hilos" >"$p.log" 2>&1; then
            grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
            grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
            grep '^cpu_lector:' "$p.notas"
        else
            tail -12 "$p.log"
        fi
    done
done
kill -TERM "$carga" 2>/dev/null || true
wait "$carga" 2>/dev/null || true
carga=
cp "$d/externo-orig.sh" scripts/medir-externo-foco.sh
git diff --exit-code
scripts/verificar.sh --json >"$d/verificacion.json" 2>"$d/verificacion.stderr" || { cat "$d/verificacion.json"; exit 1; }
python3 -B scripts/evidencia_linux.py emitir --salida "$d/evidencia-linux.json" <"$d/verificacion.json"
