set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
python3 - <<'PY'
from pathlib import Path

def cambiar(ruta, ediciones):
    p = Path(ruta)
    s = p.read_text()
    for a, b in ediciones:
        assert s.count(a) == 1, (ruta, a)
        s = s.replace(a, b)
    p.write_text(s)

cambiar("crates/infraestructura_voz/src/piper_motor.rs", [
    ("pub(super) struct Orden {", "pub(super) struct Orden {\n    pub(super) sonda_id: u64,"),
    ("        let mut orden = Orden {", "        let mut orden = Orden {\n            sonda_id: self.ultimo,"),
])

cambiar("crates/infraestructura_voz/src/piper_motor/trabajo.rs", [
    ("pub(super) struct EstadoHilo<'a> {", "pub(super) struct EstadoHilo<'a> {\n    sonda_id: u64,"),
    ("    let mut estado = EstadoHilo {", "    let mut estado = EstadoHilo {\n        sonda_id: 0,"),
    ("                if estado.generaciones.actual() != orden.marca {",
     "                estado.sonda_id = orden.sonda_id;\n                sonda(orden.sonda_id, \"tomada\");\n                if estado.generaciones.actual() != orden.marca {\n                    sonda(orden.sonda_id, \"cola_obsoleta\");"),
    ("                let _ = sesion.decir(&orden, estado);", """                let resultado = sesion.decir(&orden, estado);
                let etapa = if estado.generaciones.es_actual(orden.marca) {
                    if resultado.is_ok() { "fin" } else { "fallo" }
                } else { "cortada" };
                sonda(orden.sonda_id, etapa);"""),
    ("        self.fonemizar(&texto_c, &mut ipa)?;", """        sonda(orden.sonda_id, "fonemas_inicio");
        self.fonemizar(&texto_c, &mut ipa)?;
        sonda(orden.sonda_id, "fonemas_fin");"""),
    ("        let latente = self", """        sonda(estado.sonda_id, "codificacion_inicio");
        let latente = self"""),
    ("        let vigencia = VigenciaPiper::de_orden", """        if estado.generaciones.es_actual(marca) {
            sonda(estado.sonda_id, "codificacion_fin");
        } else {
            sonda(estado.sonda_id, "codificacion_obsoleta");
        }
        let vigencia = VigenciaPiper::de_orden"""),
    ("        *inicio = false;", """        if *inicio {
            sonda(estado.sonda_id, "pcm_publicado");
        }
        *inicio = false;"""),
])
p = Path("crates/infraestructura_voz/src/piper_motor/trabajo.rs")
with p.open("a") as f:
    f.write("""
fn sonda(id: u64, etapa: &str) {
    static BASE: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let nanos = BASE.get_or_init(std::time::Instant::now).elapsed().as_nanos();
    eprintln!("sonda_piper orden={id} etapa={etapa} ns={nanos}");
}
""")
p = Path("crates/arranque/src/lector/voz.rs")
s = p.read_text()
ancla = "    fn anotar_causa_de_orden(&mut self) {\n        let orden = self.motor.ultima_orden();\n"
assert s.count(ancla) == 1
p.write_text(s.replace(ancla, ancla + '        eprintln!("sonda_causa orden={orden} causa={}", self.causa_proxima);\n'))

PY
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
for serie in rapido-1 lento-1 lento-2 rapido-2; do
  intervalo=83
  case "$serie" in lento-*) intervalo=667 ;; esac
  echo "$serie"
  p="$d/$serie"
  timeout 95 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
    --salida "$p" --escenario eco --eventos 12 --tecleo-ms "$intervalo" \
    --opciones "--voz daniela --onnxruntime $ort --voces $voz" >"$p.log" 2>&1 || { tail -10 "$p.log"; continue; }
  grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
  grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
done
