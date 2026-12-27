#!/usr/bin/env bash
# Cost of ONNX Runtime around the OpenVINO plugin while Daniela speaks.
# Usage: measure-layer.sh PIPER_BENCHMARK PROFILED_RUNTIME REAL_RUNTIME PLUGIN VOICE_FOLDER EMPTY_OUTPUT
set -euo pipefail
benchmark=$1 profiled=$2 plugin=$4 voice=$5 output=$6 name=es_AR-daniela-high
here=$(cd "$(dirname "$0")" && pwd)
export PROFILED_RUNTIME=$3 ORT_DISABLE_TELEMETRY=1
for device in native openvino; do
  options=(); [[ $device == native ]] || options=(--openvino cpu "$plugin")
  PROFILE_PREFIX="$output/$device" "$benchmark" "$profiled" "$voice/$name.onnx.json" \
    "$voice/transmision/$name.encoder.onnx" "$voice/transmision/$name.decoder.onnx" \
    30 --perfil 2,2,64,128,16 "${options[@]}" >"$output/$device.csv"
done
python3 -B "$here/layer-cost.py" "$output"/*.json
