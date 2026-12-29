#!/usr/bin/env bash
# full verification of blindtext: format, clippy, tests, audit and deny. It runs all steps even if
# one fails and gives the summary at the end.
#
# exit codes: 0 all passed, 1 some gate failed, 2 some was skipped or incorrect usage.
set -uo pipefail

root=$(cd "$(dirname "$0")/.." && pwd) || exit 2
cd "$root" || exit 2
# Some checks are Python assertions, which an optimized interpreter leaves out.
unset PYTHONOPTIMIZE
# shellcheck source=lib/output_result.sh
source "$root/scripts/lib/output_result.sh"

usage_text="uso: scripts/verify_project.sh [--detalle] [--json]
  --detalle  muestra toda la salida de cada herramienta
  --json     imprime un objeto json con los pasos y el resultado
códigos de salida: 0 todo pasó, 1 algo falló, 2 salteada o uso incorrecto"
output_start "$usage_text" "$@"

# cargo steps that are installed separately; it says which one is missing and how to install it.
step_with_tool() {
  local object_name="$1" binary="$2" tracking_path="$3"
  shift 3
  if command -v "$binary" >/dev/null 2>&1; then
    output_step "$object_name" "$tracking_path" "$@"
  else
    output_step_missing "$object_name" "falta $binary. instalalo con: cargo install --locked $binary"
  fi
}

is_linux=1
total=8
if [ "$(uname -s)" != "Linux" ]; then
  is_linux=0
  total=10
fi

output_begin "$total"
if [ "$is_linux" -eq 0 ]; then
  output_notice "las pruebas corrieron en este sistema y no en linux, que es el de destino"
  output_notice "la compuerta de latencia solo corre en linux: se saltea en este sistema"
fi

# The evidence is about the sources of now, so a change during the run is noticed.
noted_sources=
if [ "$is_linux" -eq 1 ] && [ -n "${BLINDTEXT_EMITIR_EVIDENCIA_LINUX:-}" ]; then
  noted_sources=$(mktemp "${TMPDIR:-/tmp}/blindtext-fuentes.XXXXXX") || exit 2
  trap 'rm -f -- "$noted_sources"' EXIT
  python3 scripts/linux_evidence.py anotar --salida "$noted_sources" >&2 || exit 2
fi

# The detector is built in its own target, leaves no artifacts outside cleanup.
verify_format() {
  cargo fmt --check || return 1
  cargo fmt --manifest-path scripts/estandar_global/detector/Cargo.toml --check
}

verify_clippy() {
  local destination="${CARGO_TARGET_DIR:-$root/target}/estandar-global"
  cargo clippy --workspace --all-targets --all-features -- -D warnings || return 1
  cargo clippy --manifest-path scripts/estandar_global/detector/Cargo.toml \
    --all-targets --locked --target-dir "$destination" -- -D warnings
}

verify_audit() {
  cargo audit || return 1
  cargo audit --no-fetch --file scripts/estandar_global/detector/Cargo.lock
}

verify_deny() {
  cargo deny check || return 1
  cargo deny --manifest-path scripts/estandar_global/detector/Cargo.toml \
    --config "$root/deny.toml" check
}

verify_behavior() {
  local registration source_code
  command -v python3 >/dev/null 2>&1 || return 2
  registration=$(mktemp "${TMPDIR:-/tmp}/blindtext-pruebas.XXXXXX") || return 1
  cargo test --workspace --exclude architecture_tests >"$registration" 2>&1
  source_code=$?
  cat "$registration"
  if [ "$source_code" -eq 0 ]; then
    python3 scripts/check-tests.py "$registration"
    source_code=$?
  else
    source_code=1
  fi
  rm -f "$registration"
  if [ "$source_code" -eq 2 ] && [ "$is_linux" -eq 0 ] && [ -n "${BLINDTEXT_EVIDENCIA_LINUX:-}" ]; then
    python3 scripts/linux_evidence.py verificar "$BLINDTEXT_EVIDENCIA_LINUX"
    return "$?"
  fi
  return "$source_code"
}

# Compares the compiled route with the XML sources, without using the table as oracle.
verify_emojis() {
  local trace source_code
  trace=$(mktemp "${TMPDIR:-/tmp}/blindtext-emojis.XXXXXX") || return 1
  cargo run --quiet -p end_to_end_tests --example real_emojis -- \
    recursos/unicode/emoji-18.0/emoji-test.txt >"$trace"
  source_code=$?
  if [ "$source_code" -eq 0 ]; then
    python3 -B scripts/check-emojis.py "$trace"
    source_code=$?
  fi
  if [ "$source_code" -ne 0 ]; then
    echo "testigo de emojis sin aprobar: $trace"
    return "$source_code"
  fi
  rm -f "$trace"
}

# Build one program and print the path that Cargo reports. The usual one may hold an older program when
# the account builds for a target of its own.
build_program() { # NAME CARGO_ARGUMENT...
  local name="$1"
  shift
  cargo build --message-format=json-render-diagnostics "$@" | python3 -B scripts/built_program.py "$name"
}

# Latency gate (f01.031): the synthetic bench against docs/mediciones/linea-base.toml. A failure is
# repeated once with other seeds, so the meter's randomness does not break it; a real regression
# fails both times. A lack of tools or of private pipewire gives 2 (skipped).
verify_latency_synthetic() {
  local binary source_code
  binary=$(build_program blindtext -p startup_layer --bin blindtext) || return 1
  scripts/latency-benchmark.sh --binario "$binary"
  source_code=$?
  if [ "$source_code" -eq 1 ]; then
    echo "la latencia no pasó; se repite una vez con otras semillas"
    scripts/latency-benchmark.sh --binario "$binary" --semilla-inicial 11
    source_code=$?
  fi
  return "$source_code"
}

# E4 is measured in independent processes with the profile of the historical series.
verify_normalization() {
  local destination="${CARGO_TARGET_DIR:-$root/target}" binary temporary source_code
  if ! python3 -B -c 'import tomllib; from hashlib import file_digest' >/dev/null 2>&1; then
    echo "aviso: el banco de normalización necesita Python 3.11 o posterior"
    return 2
  fi
  binary=$(build_program normalization_cost --locked --profile measurement --target-dir "$destination" \
    -p end_to_end_tests --example normalization_cost) || return 1
  temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-normalizacion.XXXXXX") || return 2
  python3 -B scripts/normalization-benchmark.py --solo-e4 \
    "$binary" "$temporary/corridas"
  source_code=$?
  if [ "$source_code" -eq 0 ]; then
    rm -rf -- "$temporary"
  else
    echo "banco de normalización sin aprobar. Registros en $temporary"
  fi
  return "$source_code"
}

# Speed against the reader of the previous version, whose program is in BLINDTEXT_PREVIOUS_READER. Both have
# the profile of a version. A loss is repeated once with other seeds, and a real one fails both times.
verify_against_previous() {
  local binary source_code
  if [ -z "${BLINDTEXT_PREVIOUS_READER:-}" ]; then
    echo "aviso: falta BLINDTEXT_PREVIOUS_READER, el programa de la versión anterior"
    return 2
  fi
  binary=$(build_program blindtext --release --locked -p startup_layer --bin blindtext) || return 1
  python3 -B scripts/compare-with-previous.py "$BLINDTEXT_PREVIOUS_READER" "$binary"
  source_code=$?
  if [ "$source_code" -eq 1 ]; then
    echo "el lector salió más lento que el anterior; se repite una vez con otras semillas"
    python3 -B scripts/compare-with-previous.py "$BLINDTEXT_PREVIOUS_READER" "$binary" --first-seed 21
    source_code=$?
  fi
  return "$source_code"
}

# Every measurement runs, and the worst answer is the one of the step.
verify_latency() {
  local measurement status=0 answer
  for measurement in verify_latency_synthetic verify_normalization verify_against_previous; do
    "$measurement"
    answer=$?
    case "$answer" in
      0) ;;
      2) [ "$status" -ne 0 ] || status=2 ;;
      *) status=1 ;;
    esac
  done
  return "$status"
}

verify_architecture() {
  local destination="${CARGO_TARGET_DIR:-$root/target}/estandar-global"
  command -v python3 >/dev/null 2>&1 || return 2
  cargo build --manifest-path scripts/estandar_global/detector/Cargo.toml \
    --locked --target-dir "$destination" || return 1
  cargo test --manifest-path scripts/estandar_global/detector/Cargo.toml \
    --locked --target-dir "$destination" || return 1
  cargo test -p architecture_tests || return 1
  python3 -m unittest discover -s scripts/estandar_global -p 'pruebas*.py' || return 1
  python3 scripts/output-tests.py || return 1
  python3 scripts/linux-evidence-tests.py || return 1
  python3 -B scripts/check-scripts-tests.py || return 1
  python3 -B scripts/first-pcm-tests.py || return 1
  python3 -B scripts/latency-reinjection-tests.py || return 1
  python3 -B scripts/vscode-accessibility-tests.py || return 1
  python3 -B scripts/latency-gate-tests.py || return 1
  python3 -B scripts/compare-with-previous-tests.py || return 1
  python3 -B scripts/normalization-gate-tests.py || return 1
  python3 -B docs/pruebas/deletreo/pruebas_traza.py || return 1
  python3 -B scripts/login-reader-tests.py || return 1
  python3 -B scripts/system-installers-tests.py || return 1
  python3 -B scripts/extract-onnx-runtime-tests.py || return 1
  python3 -B scripts/install-openvino-tests.py || return 1
  python3 -B scripts/flatten-daniela-decoder-tests.py || return 1
  python3 -B scripts/summarize-piper-benchmark-tests.py || return 1
  python3 -B scripts/choose-daniela-device-tests.py || return 1
  python3 -B scripts/measure-piper-profile-tests.py || return 1
  bash scripts/install-daniela-tests.sh || return 1
  python3 -B scripts/prepare-live-image-tests.py || return 1
  python3 -B scripts/integrate-tests.py || return 1
  python3 -B scripts/generate-emojis.py --comprobar || return 1
  python3 -B scripts/generate-symbols.py --check || return 1
  python3 -B scripts/emoji-tests.py || return 1
  python3 -B scripts/check-emojis-tests.py || return 1
  python3 -B scripts/measurement-scripts-tests.py || return 1
  python3 -B scripts/focus-bench-tests.py || return 1
  python3 -B scripts/measurement-analysis-tests.py || return 1
  python3 -B scripts/measurement-guards-tests.py || return 1
  python3 -B scripts/measurement-endings-tests.py || return 1
  python3 -B scripts/measurement-races-tests.py || return 1
  python3 -B scripts/acceptance-judges-tests.py || return 1
  verify_emojis || return 1
  python3 scripts/estandar_global/verificar.py --modo topes
}

output_step "formato" "corré cargo fmt para corregirlo" verify_format
output_step "clippy" "corregí los avisos que muestra el detalle" verify_clippy
if [ "$is_linux" -eq 0 ]; then
  output_step "clippy x86_64" "corregí los avisos que muestra el detalle" \
    cargo clippy --workspace --all-targets --all-features --target x86_64-unknown-linux-gnu -- -D warnings
  output_step "check aarch64" "mirá el error de compilación en el detalle" \
    cargo check --workspace --all-targets --target aarch64-unknown-linux-gnu
  # It gives the same on any system, and the Linux machine does not need the tools.
  output_step "scripts" "corregí lo que muestra el detalle; si falta una herramienta, dice cuál" \
    python3 -B scripts/check-scripts.py
fi
output_step "arquitectura" "revisá las capas, topes, guías y la deuda congelada" verify_architecture
output_step "pruebas" "revisá fallos y casos que requieren Linux real" verify_behavior
if [ "$is_linux" -eq 1 ]; then
  output_step "latencia" "mirá qué etapa o frase superó su tope en el detalle" \
    verify_latency
fi
step_with_tool "audit" cargo-audit "actualizá o reemplazá la dependencia con aviso" verify_audit
step_with_tool "deny" cargo-deny "revisá licencias, fuentes y dependencias" verify_deny
output_step "duplicación" "revisá duplicación nueva o entradas corregidas de la lista congelada" \
  python3 scripts/estandar_global/verificar.py --modo duplicacion
# Only a complete Linux run can publish evidence for another host.
publish_evidence_linux() {
  local current_status
  if [ -z "${BLINDTEXT_EMITIR_EVIDENCIA_LINUX:-}" ]; then
    return 0
  fi
  if [ "$is_linux" -ne 1 ]; then
    return 2
  fi
  for current_status in "${OUTPUT_STATES[@]}"; do
    if [ "$current_status" != ok ]; then
      return 0
    fi
  done
  output_json "${#OUTPUT_NAMES[@]}" 0 0 | \
    python3 scripts/linux_evidence.py emitir --salida "$BLINDTEXT_EMITIR_EVIDENCIA_LINUX" \
      --antes "$noted_sources" >&2
}

publish_evidence_linux
evidence_code=$?
if [ "$evidence_code" -ne 0 ]; then
  OUTPUT_TOTAL=$((OUTPUT_TOTAL + 1))
  output_start_step "publicación de evidencia Linux"
  if [ "$evidence_code" -eq 2 ]; then
    output_end_step evidencia salteada "la evidencia solo se emite desde Linux" ""
  else
    output_end_step evidencia fallo "no se pudo publicar la evidencia Linux; no se declara éxito compuesto" ""
  fi
fi
output_final
