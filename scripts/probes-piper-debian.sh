#!/bin/sh
# Repeats ONNX Runtime's cut and Daniela's inference on Linux.
set -eu

usage_text() {
  printf '%s\n' 'Usage: scripts/probes-piper-debian.sh LIBRARY_SO VOICE_DIRECTORY [HEADERS_DIRECTORY]'
}

error_input() {
  printf 'Error: %s\n' "$1" >&2
  exit 2
}

step() {
  object_name=$1
  deadline=$2
  shift 2
  printf 'Running %s.\n' "$object_name"
  if timeout -k 5s "$deadline" "$@"; then
    printf 'Passed: %s.\n' "$object_name"
  else
    current_status=$?
    printf 'Error in %s (code %s).\n' "$object_name" "$current_status" >&2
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
[ "$(uname -s)" = Linux ] || error_input 'The probes of Debian only run on Linux.'

# Resolve the paths from the caller's directory before entering the repository.
library=$(realpath -- "$1") || error_input 'Give an ONNX Runtime library that exists.'
voice=$(realpath -- "$2") || error_input 'Give the folder of Daniela High.'
[ -f "$library" ] && [ -r "$library" ] || error_input "Cannot read $library."
json="$voice/es_AR-daniela-high.onnx.json"
serializer="$voice/transmision/es_AR-daniela-high.encoder.onnx"
message_decoder="$voice/transmision/es_AR-daniela-high.decoder.onnx"
for file_item in "$json" "$serializer" "$message_decoder"; do
  [ -f "$file_item" ] && [ -r "$file_item" ] || error_input "Cannot read $file_item."
done
if [ "$#" -eq 3 ]; then
  headers=$(realpath -- "$3") || error_input 'Give a folder of headers that exists.'
  [ -d "$headers" ] || error_input "A folder of headers was expected in $headers."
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
  step 'ABI of ONNX Runtime' 30s cc -std=c17 -Wall -Wextra -Werror -pedantic \
    -Wno-error=pedantic -I "$headers" -fsyntax-only "$abi/check-layout.c" \
    "$abi/convertir_daniela.c"
fi
step 'making of the Loop model' 15s python3 -B "$abi/generar_bucle.py" "$temporary/bucle.onnx"
step 'cut of an ONNX inference' 300s cargo run --locked --offline -p ffi_onnxruntime \
  --example check_cancellation -- "$library" "$temporary/bucle.onnx"
step 'inference of Daniela High' 300s cargo run --locked --offline -p infrastructure_speech \
  --example check_piper_encoder -- "$library" "$json" "$serializer" "$message_decoder"
