#!/usr/bin/env bash
# Offline regression for the Daniela High installer.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
case=$(mktemp -d "${TMPDIR:-/tmp}/tests-install-daniela.XXXXXXXX")
trap 'rm -rf -- "$case"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$case/bin" "$case/lib"
cp -- "$root/scripts/lib/publish_directory.py" "$case/lib/"

fail_operation() {
  printf 'Failure: %s\n' "$1" >&2
  cat "$case/output" >&2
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
      truncated) printf 'model' ;;
      exceeded) printf 'model extra' ;;
      timed_out)
        printf 'modelo'
        exit 28
        ;;
      *) printf 'modelo' ;;
    esac
    ;;
  "${options[*]} 18 $base/es_AR-daniela-high.onnx.json")
    printf 'configuración\n' >> "$CALLS_CURL"
    case "$MODE_CURL" in
      sum) printf '{"voz":"damiela"}\n' ;;
      concurrency)
        mkdir -- "$DESTINATION_TEST"
        printf '{"voz":"daniela"}\n'
        ;;
      *) printf '{"voz":"daniela"}\n' ;;
    esac
    ;;
  *)
    printf 'Unexpected arguments of the download: %s\n' "$*" >&2
    exit 1
    ;;
esac
CURL
chmod 700 "$case/bin/curl"
export PATH="$case/bin:$PATH"
export CALLS_CURL="$case/calls"
voice=es_AR-daniela-high

prepare_case() {
  export MODE_CURL="$1"
  export XDG_DATA_HOME="$case/data $1"
  export DESTINATION_TEST="$XDG_DATA_HOME/blindtext/voces/$voice"
  : > "$CALLS_CURL"
  : > "$case/output"
}

execute() {
  bash "$case/instalar.sh" > "$case/output" 2>&1
}

check_files() {
  cmp "$case/model" "$DESTINATION_TEST/$voice.onnx" || fail_operation 'The model changed.'
  cmp "$case/configuration" "$DESTINATION_TEST/$voice.onnx.json" \
    || fail_operation 'The configuration changed.'
}

check_cleanup() {
  local folder
  for folder in "${DESTINATION_TEST%/*}/.$voice."*; do
    [ ! -e "$folder" ] || fail_operation "The temporary folder $folder was left."
  done
}

printf 'modelo' > "$case/model"
printf '{"voz":"daniela"}\n' > "$case/configuration"

prepare_case correct
execute || fail_operation 'The correct case had to install both files.'
check_files
check_cleanup
: > "$CALLS_CURL"
if execute; then
  fail_operation 'A second installation had to refuse the destination that exists.'
fi
[ ! -s "$CALLS_CURL" ] || fail_operation 'The second installation tried to download.'
check_files

test_download_failed() {
  local operation_mode="$1" correspondence="$2" quantity="$3"
  prepare_case "$operation_mode"
  if execute; then
    fail_operation "The case $operation_mode had to fail."
  fi
  grep -Fq "$correspondence" "$case/output" || fail_operation "Unexpected error in $operation_mode."
  [ "$(wc -l < "$CALLS_CURL")" -eq "$quantity" ] \
    || fail_operation "Unexpected number of downloads in $operation_mode."
  [ ! -e "$DESTINATION_TEST" ] || fail_operation "A destination was published in $operation_mode."
  check_cleanup
}

test_download_failed truncated "Tamaño incorrecto de $voice.onnx." 1
test_download_failed exceeded "Tamaño incorrecto de $voice.onnx." 1
test_download_failed timed_out "Falló la descarga de $voice.onnx" 1
test_download_failed sum "SHA-256 incorrecto de $voice.onnx.json." 2

prepare_case link
mkdir -p -- "${DESTINATION_TEST%/*}"
ln -s -- "$case/missing" "$DESTINATION_TEST"
if execute; then
  fail_operation 'The installer had to keep the link that exists.'
fi
[ ! -s "$CALLS_CURL" ] || fail_operation 'The installer tried to download with a previous link there.'
[ "$(readlink "$DESTINATION_TEST")" = "$case/missing" ] || fail_operation 'The link changed.'

prepare_case concurrency
if execute; then
  fail_operation 'The installer had to keep the folder created during the download.'
fi
grep -Fq 'ya existe el destino' "$case/output" || fail_operation 'Unexpected conflict.'
[ -d "$DESTINATION_TEST" ] || fail_operation 'The previous folder was lost.'
[ -z "$(ls -A -- "$DESTINATION_TEST")" ] || fail_operation 'The previous folder received files.'
check_cleanup

prepare_case relative_path
export HOME="$case/home with spaces"
export XDG_DATA_HOME=relative
export DESTINATION_TEST="$HOME/.local/share/blindtext/voces/$voice"
execute || fail_operation 'The relative path had to use the usual data folder.'
check_files
check_cleanup

printf 'Passed: installation, limits, integrity, cleanup and existing destination.\n'
