#!/usr/bin/env bash
# Offline regression for the Daniela High installer.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
case=$(mktemp -d "${TMPDIR:-/tmp}/pruebas-instalar-daniela.XXXXXXXX")
trap 'rm -rf -- "$case"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$case/bin" "$case/lib"
cp -- "$root/scripts/lib/publish_directory.py" "$case/lib/"

fail_operation() {
  printf 'Fallo: %s\n' "$1" >&2
  cat "$case/salida" >&2
  exit 1
}

# Only the sizes and checksums are changed in this disposable copy.
sum_model_fixed=7ceb1fc0dab349418c5b54a639ae9ee595212d7c9ea422220d8419163d5cc985
sum_json_fixed=aedbf69647e1d754c62ecf8e0366ca5f16af3e768e3c6b5329af6eb6bde3852b
sum_model_test=8cce676e2f83bf17677057a2ed35e199bb465755e22987c1cff8c9e8bcd1e480
sum_json_test=2b3721c3bbf83f8df11325654fd49048eb16afb2a141f3b574d7471c9b910125
sed \
  -e 's/ 114199011 / 6 /' \
  -e 's/ 7248 / 18 /' \
  -e "s/$sum_model_fixed/$sum_model_test/" \
  -e "s/$sum_json_fixed/$sum_json_test/" \
  "$root/scripts/install-daniela.sh" > "$case/instalar.sh"

cat > "$case/bin/curl" <<'CURL'
#!/usr/bin/env bash
set -euo pipefail
audit=375a0fe641dea077c2a47b4e9a056d6da521eed3
base=https://huggingface.co/rhasspy/piper-voices/resolve/$audit/es/es_AR/daniela/high
options=(--disable --fail --location --silent --show-error
  --proto =https --proto-redir =https --max-redirs 5
  --connect-timeout 15 --max-time 600 --max-filesize)
case "$*" in
  "${options[*]} 6 $base/es_AR-daniela-high.onnx")
    printf 'modelo\n' >> "$CALLS_CURL"
    case "$MODE_CURL" in
      truncado) printf 'model' ;;
      excedido) printf 'modelo extra' ;;
      agotado)
        printf 'modelo'
        exit 28
        ;;
      *) printf 'modelo' ;;
    esac
    ;;
  "${options[*]} 18 $base/es_AR-daniela-high.onnx.json")
    printf 'configuración\n' >> "$CALLS_CURL"
    case "$MODE_CURL" in
      suma) printf '{"voz":"damiela"}\n' ;;
      concurrencia)
        mkdir -- "$DESTINATION_TEST"
        printf '{"voz":"daniela"}\n'
        ;;
      *) printf '{"voz":"daniela"}\n' ;;
    esac
    ;;
  *)
    printf 'Argumentos de descarga inesperados: %s\n' "$*" >&2
    exit 1
    ;;
esac
CURL
chmod 700 "$case/bin/curl"
export PATH="$case/bin:$PATH"
export CALLS_CURL="$case/llamadas"
voice=es_AR-daniela-high

prepare_case() {
  export MODE_CURL="$1"
  export XDG_DATA_HOME="$case/datos $1"
  export DESTINATION_TEST="$XDG_DATA_HOME/blindtext/voces/$voice"
  : > "$CALLS_CURL"
  : > "$case/salida"
}

execute() {
  bash "$case/instalar.sh" > "$case/salida" 2>&1
}

check_files() {
  cmp "$case/modelo" "$DESTINATION_TEST/$voice.onnx" || fail_operation 'El modelo cambió.'
  cmp "$case/configuracion" "$DESTINATION_TEST/$voice.onnx.json" \
    || fail_operation 'La configuración cambió.'
}

check_cleanup() {
  local folder
  for folder in "${DESTINATION_TEST%/*}/.$voice."*; do
    [ ! -e "$folder" ] || fail_operation "Quedó el directorio temporal $folder."
  done
}

printf 'modelo' > "$case/modelo"
printf '{"voz":"daniela"}\n' > "$case/configuracion"

prepare_case correcto
execute || fail_operation 'El caso correcto debía instalar los dos archivos.'
check_files
check_cleanup
: > "$CALLS_CURL"
if execute; then
  fail_operation 'Una segunda instalación debía rechazar el destino existente.'
fi
[ ! -s "$CALLS_CURL" ] || fail_operation 'La segunda instalación intentó descargar.'
check_files

test_download_failed() {
  local operation_mode="$1" correspondence="$2" quantity="$3"
  prepare_case "$operation_mode"
  if execute; then
    fail_operation "El caso $operation_mode debía fallar."
  fi
  grep -Fq "$correspondence" "$case/salida" || fail_operation "Error inesperado en $operation_mode."
  [ "$(wc -l < "$CALLS_CURL")" -eq "$quantity" ] \
    || fail_operation "Cantidad de descargas inesperada en $operation_mode."
  [ ! -e "$DESTINATION_TEST" ] || fail_operation "Se publicó un destino en $operation_mode."
  check_cleanup
}

test_download_failed truncado "Tamaño incorrecto de $voice.onnx." 1
test_download_failed excedido "Tamaño incorrecto de $voice.onnx." 1
test_download_failed agotado "Falló la descarga de $voice.onnx" 1
test_download_failed suma "SHA-256 incorrecto de $voice.onnx.json." 2

prepare_case enlace
mkdir -p -- "${DESTINATION_TEST%/*}"
ln -s -- "$case/ausente" "$DESTINATION_TEST"
if execute; then
  fail_operation 'El instalador debía preservar el enlace existente.'
fi
[ ! -s "$CALLS_CURL" ] || fail_operation 'El instalador intentó descargar ante un enlace previo.'
[ "$(readlink "$DESTINATION_TEST")" = "$case/ausente" ] || fail_operation 'El enlace cambió.'

prepare_case concurrencia
if execute; then
  fail_operation 'El instalador debía preservar el directorio creado durante la descarga.'
fi
grep -Fq 'ya existe el destino' "$case/salida" || fail_operation 'Conflicto inesperado.'
[ -d "$DESTINATION_TEST" ] || fail_operation 'El directorio previo se perdió.'
[ -z "$(ls -A -- "$DESTINATION_TEST")" ] || fail_operation 'El directorio previo recibió archivos.'
check_cleanup

prepare_case ruta_relativa
export HOME="$case/casa con espacios"
export XDG_DATA_HOME=relativa
export DESTINATION_TEST="$HOME/.local/share/blindtext/voces/$voice"
execute || fail_operation 'La ruta relativa debía usar el directorio de datos habitual.'
check_files
check_cleanup

printf 'Correcto. Instalación, límites, integridad, limpieza y destino existente.\n'
