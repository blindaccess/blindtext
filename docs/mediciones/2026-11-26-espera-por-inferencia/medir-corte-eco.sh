set -euo pipefail
d=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$d/repo"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$d/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 ORT_DISABLE_TELEMETRY=1
unset SSH_CONNECTION SSH_CLIENT SSH_TTY
trap 'cargo clean --target-dir "$CARGO_TARGET_DIR" >"$d/limpieza.log" 2>&1 && test ! -e "$CARGO_TARGET_DIR"' EXIT
git apply --unidiff-zero "$d/pool-dedicado.patch"
python3 - <<'PY'
from pathlib import Path

p = Path("crates/infraestructura_voz/src/piper_motor/trabajo.rs")
texto = p.read_text()
anterior = "    let codificador = CodificadorPiper::preparar("
assert texto.count(anterior) == 1
texto = texto.replace(anterior, """    let hilos = if std::env::var_os("BLINDTEXT_SONDA_CORTAR_ESPERA").is_some() {
        HilosSesion::Dedicados(modelos.hilos())
    } else {
        HilosSesion::Compartidos
    };
    eprintln!("sonda_pool: {}", match hilos {
        HilosSesion::Dedicados(_) => "dedicado",
        HilosSesion::Compartidos => "global",
    });
    let codificador = CodificadorPiper::preparar(""")
assert texto.count("        HilosSesion::Compartidos,") == 1
texto = texto.replace("        HilosSesion::Compartidos,", "        hilos,")
texto = texto.replace("preparar_decodificador(&entorno, &modelo_decodificador)?", "preparar_decodificador(&entorno, &modelo_decodificador, hilos)?")
texto = texto.replace("""    modelo: &'modelo [u8],
) -> Result<DecodificadorPiper""", """    modelo: &'modelo [u8],
    hilos: HilosSesion,
) -> Result<DecodificadorPiper""")
texto = texto.replace("preparar_daniela(entorno, modelo, HilosSesion::Compartidos, MARGEN_TRAMOS)", "preparar_daniela(entorno, modelo, hilos, MARGEN_TRAMOS)")
p.write_text(texto)
p = Path("crates/ffi_onnxruntime/src/nativo/entorno.rs")
texto = p.read_text()
anterior = '                if std::env::var_os("BLINDTEXT_SONDA_CORTAR_ESPERA").is_some() {'
assert texto.count(anterior) == 1
p.write_text(texto.replace(anterior, anterior + '''
                    api.verificar(
                        "AddSessionConfigEntry",
                        (api.configurar_sesion)(
                            puntero,
                            c"session.intra_op.allow_spinning".as_ptr(),
                            c"1".as_ptr(),
                        ),
                    )?;'''))
PY
cargo build --offline --locked --release -p arranque --bin blindtext >"$d/compilar.log" 2>&1 || { tail -30 "$d/compilar.log"; exit 1; }
exe="$CARGO_TARGET_DIR/release/blindtext"
ort="$HOME/ort-1.31.1/libonnxruntime.so.1.31.1"
voz="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
sha256sum "$exe" >"$d/binario.sha256"
for caso in corte:global-1 corte:dedicado-1 corte:dedicado-2 corte:global-2 eco:dedicado-1 eco:global-1 eco:global-2 eco:dedicado-2; do
  escenario=${caso%:*}
  ensayo=${caso#*:}
  modo=${ensayo%-*}
  unset BLINDTEXT_SONDA_CORTAR_ESPERA
  case "$modo" in dedicado) export BLINDTEXT_SONDA_CORTAR_ESPERA=1 ;; esac
  p="$d/$escenario-$ensayo"
  echo "$caso"
  opciones=(--tecleo-ms 83)
  if test "$escenario" = corte; then opciones=(--intervalo-ms 2200 --tecla-corte 0x61); fi
  timeout 95 scripts/medir-externo-foco.sh --sujeto blindtext --binario "$exe" \
    --salida "$p" --escenario "$escenario" --eventos 12 "${opciones[@]}" \
    --opciones "--voz daniela --onnxruntime $ort --voces $voz" >"$p.log" 2>&1 || { tail -10 "$p.log"; continue; }
  grep -Fx 'motor_voz: nombre=daniela' "$p.interno"
  grep -Fx "sonda_pool: $modo" "$p.errores"
  grep -Fx 'marcas_perdidas: cantidad=0' "$p.interno"
done
