#!/bin/sh
# builds the package separate from the Daniela voice for Debian 13 x86_64: ONNX Runtime 1.31.1 and
# the voice already split into encoder and decoder, with its installer and its licenses. Linux only.
#
# uso: scripts/package-daniela.sh [--ort DIR] [--voz DIR] [--salida DIR] [--benchmark-binary PATH]
#   [--flat-decoder PATH]
#
# --ort is the extracted folder of ONNX Runtime 1.31.1 (scripts/extract-onnx-runtime.py), with
# `libonnxruntime.so.1.31.1`, `LICENSE` and `ThirdPartyNotices.txt`; by default ~/ort-1.31.1. --voz
# is the installed and split voice (scripts/install-daniela.sh and scripts/split-daniela.py); by
# default ~/.local/share/blindtext/voces/es_AR-daniela-high. --salida, by default ~/paquetes.
# --flat-decoder uses a decoder as it is instead of converting the one of --voz.
set -u
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 2
ort="$HOME/ort-1.31.1"
voice="$HOME/.local/share/blindtext/voces/es_AR-daniela-high"
output_result="$HOME/paquetes"
benchmark_binary=
flat_decoder=
# Only a folder that this script creates is deleted, never one of the environment.
benchmark_scratch=
. "$root/scripts/lib/publish_package.sh" || exit 2
while [ "$#" -gt 0 ]; do
  case "$1" in
    --ort) ort=$2; shift 2 ;;
    --voz) voice=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --benchmark-binary) benchmark_binary=${2:?Missing benchmark executable}; shift 2 ;;
    --flat-decoder) flat_decoder=${2:?Missing decoder}; shift 2 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done
[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
[ "$(uname -m)" = x86_64 ] || { echo "The Daniela archive requires x86_64." >&2; exit 2; }
for file_item in "$ort/libonnxruntime.so.1.31.1" "$ort/LICENSE" "$ort/ThirdPartyNotices.txt" \
  "$voice/es_AR-daniela-high.onnx.json" "$voice/transmision/es_AR-daniela-high.encoder.onnx" \
  "${flat_decoder:-$voice/transmision/es_AR-daniela-high.decoder.onnx}"; do
  [ -f "$file_item" ] || { echo "error: falta $file_item" >&2; exit 1; }
done
# Build the portable benchmark in its own target, under the package build lock.
if [ -z "$benchmark_binary" ]; then
  benchmark_scratch=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-benchmark.XXXXXXXX") || exit 1
  trap 'rm -rf -- "$benchmark_scratch"' EXIT
  trap 'exit 143' HUP INT TERM
  (cd "$root" && flock -o "$HOME/verificar.cerrojo" nice -n 19 ionice -c 3 \
    sh -eus -- "$benchmark_scratch" <<'BUILD'
benchmark_scratch=$1
benchmark_target="$benchmark_scratch/target"
# Preserve the build result and remove the isolated target on every exit.
clean_benchmark_target() {
  build_status=$?
  trap - EXIT
  cargo clean --target-dir "$benchmark_target" || exit 1
  if [ -e "$benchmark_target" ]; then
    du -sh "$benchmark_target" >&2
    exit 1
  fi
  exit "$build_status"
}
trap clean_benchmark_target EXIT
RUSTFLAGS="-C target-cpu=x86-64" cargo build --release --locked \
  -p infrastructure_speech --example piper_benchmark --target-dir "$benchmark_target"
install -m 755 "$benchmark_target/release/examples/piper_benchmark" "$benchmark_scratch/piper_benchmark"
BUILD
  ) || exit 1
  benchmark_binary="$benchmark_scratch/piper_benchmark"
fi
[ -f "$benchmark_binary" ] && [ -x "$benchmark_binary" ] || { echo "Missing benchmark executable." >&2; exit 1; }
object_name=blindtext-daniela-es_AR-high-debian13-x86_64
destination="$output_result/$object_name"
# Everything is prepared apart, so a failure leaves the package that was there.
mkdir -p "$output_result" || exit 1
finished=$destination
staging=$(mktemp -d "$output_result/.package.XXXXXX") || exit 1
trap 'discard_staging "$staging"; rm -rf -- ${benchmark_scratch:+"$benchmark_scratch"}' EXIT
destination="$staging/$object_name"
mkdir -p "$destination/onnxruntime" "$destination/voz/transmision" "$destination/benchmark" || exit 1
install -m 644 "$ort/libonnxruntime.so.1.31.1" "$ort/LICENSE" "$ort/ThirdPartyNotices.txt" \
  "$destination/onnxruntime/" || exit 1
install -m 644 "$voice/es_AR-daniela-high.onnx.json" "$destination/voz/" || exit 1
install -m 644 "$voice/transmision/es_AR-daniela-high.encoder.onnx" \
  "$destination/voz/transmision/" || exit 1
# The flat decoder gives the same voice and is much faster on a graphics card.
packaged_decoder="$destination/voz/transmision/es_AR-daniela-high.decoder.onnx"
if [ -n "$flat_decoder" ]; then
  install -m 644 "$flat_decoder" "$packaged_decoder" || exit 1
else
  python3 -I "$root/scripts/flatten-daniela-decoder.py" \
    "$voice/transmision/es_AR-daniela-high.decoder.onnx" "$packaged_decoder" || exit 1
  chmod 644 "$packaged_decoder" || exit 1
fi
install -m 755 "$root/project_data/debian/daniela/instalar.sh" "$root/project_data/debian/daniela/desinstalar.sh" \
  "$destination/" || exit 1
install -m 644 "$root/project_data/debian/recorded-files.sh" "$root/project_data/debian/daniela/older-files" \
  "$destination/" || exit 1
install -m 644 "$root/project_data/debian/daniela/install-voice-files.py" "$destination/benchmark/" || exit 1
install -m 644 "$root/project_data/debian/daniela/LEEME.txt" "$root/project_data/debian/daniela/LICENCIA-DANIELA.txt" \
  "$destination/" || exit 1
# Include the acquisition executable and its comparison modules.
install -m 755 "$benchmark_binary" "$destination/benchmark/piper_benchmark" || exit 1
for file_item in measure-piper-profile.py summarize-piper-benchmark.py hardware_profile.py \
  piper_profile_metadata.py openvino_devices.py choose-daniela-device.py sample_statistics.py; do
  install -m 644 "$root/scripts/$file_item" "$destination/benchmark/$file_item" || exit 1
done
install -m 644 "$root/project_data/systemd/blindtext-voice-check.service" "$destination/benchmark/" || exit 1
tar -czf "$destination.tar.gz" -C "$staging" "$object_name" || exit 1
publish_package "$staging" "$object_name" "$output_result" || exit 1
echo "listo: $finished.tar.gz"
echo "tamaño: $(du -h "$finished.tar.gz" | cut -f1)"
