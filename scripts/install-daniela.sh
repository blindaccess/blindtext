#!/usr/bin/env bash
# explicit download of Daniela High's pinned model and configuration.
set -euo pipefail

fail_operation() {
  printf 'Error: %s\n' "$1" >&2
  exit 1
}

if [ "$#" -eq 1 ] && [ "$1" = --help ]; then
  printf 'Uso: scripts/install-daniela.sh\n'
  printf 'Descarga e instala Daniela High en el directorio de datos de Blindtext.\n'
  exit 0
fi
if [ "$#" -ne 0 ]; then
  printf 'Uso: scripts/install-daniela.sh [--help]\n' >&2
  exit 2
fi
if [ "$EUID" -eq 0 ]; then
  fail_operation 'Ejecutá el instalador con tu usuario habitual.'
fi

for reader_command in curl sha256sum python3 head wc mktemp; do
  command -v "$reader_command" >/dev/null 2>&1 || fail_operation "Falta el comando $reader_command."
done

directory_script=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
voice=es_AR-daniela-high
audit=375a0fe641dea077c2a47b4e9a056d6da521eed3
base=https://huggingface.co/rhasspy/piper-voices/resolve/$audit/es/es_AR/daniela/high
timeout_connection=15
timeout_total=600

# Resolve the absolute user data directory before building the voice path.
case "${XDG_DATA_HOME:-}" in
  /*) project_data=$XDG_DATA_HOME ;;
  *) project_data=$HOME/.local/share ;;
esac
voices=$project_data/blindtext/voces
destination=$voices/$voice

if [ -e "$destination" ] || [ -L "$destination" ]; then
  fail_operation "Ya existe el destino $destination."
fi

umask 077
mkdir -p -- "$voices"
temporary=$(mktemp -d "$voices/.$voice.XXXXXXXX")
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

download_and_verify() {
  local object_name="$1" bytes_expected="$2" sum_expected="$3"
  local file_path="$temporary/$object_name" bytes summed_total

  printf 'Descargando %s.\n' "$object_name"
  # The pipe limit also covers a response without Content-Length.
  if ! curl --disable --fail --location --silent --show-error \
    --proto '=https' --proto-redir '=https' --max-redirs 5 \
    --connect-timeout "$timeout_connection" --max-time "$timeout_total" \
    --max-filesize "$bytes_expected" "$base/$object_name" \
    | head -c "$((bytes_expected + 1))" > "$file_path"; then
    fail_operation "Falló la descarga de $object_name o superó su límite de tamaño."
  fi

  bytes=$(wc -c < "$file_path") || fail_operation "No se pudo leer el tamaño de $object_name."
  [ "$bytes" -eq "$bytes_expected" ] || fail_operation "Tamaño incorrecto de $object_name."
  summed_total=$(sha256sum < "$file_path") || fail_operation "No se pudo calcular el SHA-256 de $object_name."
  [ "${summed_total%% *}" = "$sum_expected" ] || fail_operation "SHA-256 incorrecto de $object_name."
}

download_and_verify "$voice.onnx" 114199011 \
  7ceb1fc0dab349418c5b54a639ae9ee595212d7c9ea422220d8419163d5cc985
download_and_verify "$voice.onnx.json" 7248 \
  aedbf69647e1d754c62ecf8e0366ca5f16af3e768e3c6b5329af6eb6bde3852b

python3 -I "$directory_script/lib/publish_directory.py" "$temporary" "$destination"
printf 'Daniela High instalada en %s.\n' "$destination"
