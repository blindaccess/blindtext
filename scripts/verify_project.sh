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

usage_text="usage: scripts/verify_project.sh [--detalle] [--json]
  --detalle  show the whole output of each tool
  --json     print a JSON object with the steps and the result
exit codes: 0 all passed, 1 something failed, 2 skipped or wrong usage"
output_start "$usage_text" "$@"

# cargo steps that are installed separately; it says which one is missing and how to install it.
step_with_tool() {
  local object_name="$1" binary="$2" tracking_path="$3"
  shift 3
  if command -v "$binary" >/dev/null 2>&1; then
    output_step "$object_name" "$tracking_path" "$@"
  else
    output_step_missing "$object_name" "$binary is missing. Install it with: cargo install --locked $binary"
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
  output_notice "the tests ran on this system and not on Linux, which is the one that counts"
  output_notice "the latency gate only runs on Linux: it is skipped on this system"
fi

# The evidence is about the sources of now, so a change during the run is noticed.
noted_sources=
if [ "$is_linux" -eq 1 ] && [ -n "${BLINDTEXT_EMITIR_EVIDENCIA_LINUX:-}" ]; then
  noted_sources=$(mktemp "${TMPDIR:-/tmp}/blindtext-sources.XXXXXX") || exit 2
  trap 'rm -f -- "$noted_sources"' EXIT
  python3 scripts/linux_evidence.py anotar --salida "$noted_sources" >&2
  noting_code=$?
  if [ "$noting_code" -ne 0 ]; then
    output_start_step "noting the sources of the Linux evidence"
    if [ "$noting_code" -eq 2 ]; then
      output_end_step evidencia salteada "something that the evidence needs is missing" ""
    else
      output_end_step evidencia fallo "the sources could not be noted, so nothing was checked" ""
    fi
    output_final
    exit
  fi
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
  registration=$(mktemp "${TMPDIR:-/tmp}/blindtext-tests.XXXXXX") || return 1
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
    echo "the witness of the emojis did not pass: $trace"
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
    echo "the latency did not pass; it is repeated once with other seeds"
    scripts/latency-benchmark.sh --binario "$binary" --semilla-inicial 11
    source_code=$?
  fi
  return "$source_code"
}

# E4 is measured in independent processes with the profile of the historical series.
verify_normalization() {
  local destination="${CARGO_TARGET_DIR:-$root/target}" binary temporary source_code
  if ! python3 -B -c 'import tomllib; from hashlib import file_digest' >/dev/null 2>&1; then
    echo "notice: the normalization benchmark needs Python 3.11 or later"
    return 2
  fi
  binary=$(build_program normalization_cost --locked --profile measurement --target-dir "$destination" \
    -p end_to_end_tests --example normalization_cost) || return 1
  temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-normalization.XXXXXX") || return 2
  python3 -B scripts/normalization-benchmark.py --solo-e4 \
    "$binary" "$temporary/runs"
  source_code=$?
  if [ "$source_code" -eq 0 ]; then
    rm -rf -- "$temporary"
  else
    echo "the normalization benchmark did not pass. Records in $temporary"
  fi
  return "$source_code"
}

# Speed against the reader of the previous version, whose program is in BLINDTEXT_PREVIOUS_READER. Both have
# the profile of a version. A loss is repeated once with other seeds, and a real one fails both times. A run that failed is not
# repeated.
verify_against_previous() {
  local binary source_code
  if [ -z "${BLINDTEXT_PREVIOUS_READER:-}" ]; then
    echo "notice: BLINDTEXT_PREVIOUS_READER, the program of the previous version, is missing"
    return 2
  fi
  binary=$(build_program blindtext --release --locked -p startup_layer --bin blindtext) || return 1
  python3 -B scripts/compare-with-previous.py "$BLINDTEXT_PREVIOUS_READER" "$binary"
  source_code=$?
  if [ "$source_code" -eq 3 ]; then
    echo "the reader was slower than the previous one; it is repeated once with other seeds"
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

output_step "formato" "run cargo fmt to correct it" verify_format
output_step "clippy" "correct the findings of the detail" verify_clippy
if [ "$is_linux" -eq 0 ]; then
  output_step "clippy x86_64" "correct the findings of the detail" \
    cargo clippy --workspace --all-targets --all-features --target x86_64-unknown-linux-gnu -- -D warnings
  output_step "check aarch64" "see the error of the compiler in the detail" \
    cargo check --workspace --all-targets --target aarch64-unknown-linux-gnu
  # It gives the same on any system, and the Linux machine does not need the tools.
  output_step "scripts" "correct what the detail shows; if a tool is missing, it says which" \
    python3 -B scripts/check-scripts.py
fi
output_step "arquitectura" "check the layers, the limits, the guides and the frozen debt" verify_architecture
output_step "pruebas" "check the failures and the cases that need a real Linux" verify_behavior
if [ "$is_linux" -eq 1 ]; then
  output_step "latencia" "see in the detail which stage or phrase went over its limit" \
    verify_latency
fi
step_with_tool "audit" cargo-audit "update or replace the dependency that has an advisory" verify_audit
step_with_tool "deny" cargo-deny "check licenses, sources and dependencies" verify_deny
output_step "duplicación" "check new duplication, or corrected entries of the frozen list" \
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
  output_start_step "publishing the Linux evidence"
  if [ "$evidence_code" -eq 2 ]; then
    output_end_step evidencia salteada "the evidence is only issued on Linux" ""
  else
    output_end_step evidencia fallo "the Linux evidence could not be published, so the whole does not count as passed" ""
  fi
fi
output_final
