#!/bin/sh
# Repeats ONNX Runtime's cut and Daniela's inference on Linux.
set -eu

usage_text() {
  printf '%s\n' 'Uso: scripts/probes-piper-debian.sh BIBLIOTECA_SO DIRECTORIO_VOZ [DIRECTORIO_CABECERAS]'
}

error_input() {
  printf 'Error: %s\n' "$1" >&2
  exit 2
}

step() {
  object_name=$1
  deadline=$2
  shift 2
  printf 'Ejecutando %s.\n' "$object_name"
  if timeout -k 5s "$deadline" "$@"; then
    printf 'Aprobado: %s.\n' "$object_name"
  else
    current_status=$?
    printf 'Error en %s (código %s).\n' "$object_name" "$current_status" >&2
    exit "$current_status"
  fi
}

case "${1-}" in
  -h|--ayuda|--help)
    usage_text
    exit 0
    ;;
esac
if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  usage_text >&2
  exit 2
fi
[ "$(uname -s)" = Linux ] || error_input 'Las sondas de Debian solo se ejecutan en Linux.'

# Resolve the paths from the caller's directory before entering the repository.
library=$(realpath -- "$1") || error_input 'Indicá una biblioteca ONNX Runtime existente.'
voice=$(realpath -- "$2") || error_input 'Indicá el directorio de Daniela High.'
[ -f "$library" ] && [ -r "$library" ] || error_input "No se puede leer $library."
json="$voice/es_AR-daniela-high.onnx.json"
serializer="$voice/transmision/es_AR-daniela-high.encoder.onnx"
message_decoder="$voice/transmision/es_AR-daniela-high.decoder.onnx"
for file_item in "$json" "$serializer" "$message_decoder"; do
  [ -f "$file_item" ] && [ -r "$file_item" ] || error_input "No se puede leer $file_item."
done
if [ "$#" -eq 3 ]; then
  headers=$(realpath -- "$3") || error_input 'Indicá un directorio de cabeceras existente.'
  [ -d "$headers" ] || error_input "Se esperaba un directorio de cabeceras en $headers."
fi

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
abi=crates/ffi_onnxruntime/abi
temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-piper.XXXXXXXX")
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

export ORT_DISABLE_TELEMETRY=1
export RUSTUP_AUTO_INSTALL=0
if [ "$#" -eq 3 ]; then
  # the pinned 1.31.1 header has `1 << 31` in an enumeration and gcc flags it as pedantic; that
  # warning is not from our file, so it is not turned into an error.
  step 'ABI de ONNX Runtime' 30s cc -std=c17 -Wall -Wextra -Werror -pedantic \
    -Wno-error=pedantic -I "$headers" -fsyntax-only "$abi/check-layout.c" \
    "$abi/convertir_daniela.c"
fi
step 'generación del modelo Loop' 15s python3 -B "$abi/generar_bucle.py" "$temporary/bucle.onnx"
step 'corte de una inferencia ONNX' 300s cargo run --locked --offline -p ffi_onnxruntime \
  --example check_cancellation -- "$library" "$temporary/bucle.onnx"
step 'inferencia de Daniela High' 300s cargo run --locked --offline -p infrastructure_speech \
  --example check_piper_encoder -- "$library" "$json" "$serializer" "$message_decoder"
