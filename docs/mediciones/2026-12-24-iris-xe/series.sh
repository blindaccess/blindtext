#!/bin/bash
# Take one group of series of the card inside the container: series.sh phrases|widths|precision|rest|webgpu|busy
mkdir -p data
plugin=$PWD/openvino/onnxruntime_ep_openvino/libonnxruntime_providers_openvino_plugin.so.1.9.0
split=voice/es_AR-daniela-high.decoder.onnx
flat=voice/flat.onnx
bits=f16

# Decode fixed windows on the card: card WIDTH ROUNDS
card() {
  ./accelerator_probe "$PWD/libonnxruntime.so" $split $flat "$1" "$2" OpenVINOExecutionProvider "$plugin" ov_device=GPU \
    "load_config={\"GPU\":{\"PERFORMANCE_HINT\":\"LATENCY\",\"NUM_STREAMS\":\"1\",\"INFERENCE_PRECISION_HINT\":\"$bits\"}}" \
    "reshape_input=z[1,192,$1]"
}

# Decode windows with WebGPU, without the driver of the manufacturer: web MODEL WIDTHS ROUNDS
web() {
  ./accelerator_probe "$PWD/libonnxruntime.so" $split "$1" "$2" "$3" WebGpuExecutionProvider \
    "$PWD/webgpu/onnxruntime_ep_webgpu/libonnxruntime_providers_webgpu.so" version=0.6.0
}

case $1 in
  phrases)
    python3 phrases.py card $flat 10 --openvino gpu "$plugin"
    python3 phrases.py card-split-decoder $split 4 --openvino gpu "$plugin"
    python3 phrases.py processor $flat 6
    python3 phrases.py processor-split-decoder $split 6
    python3 phrases.py openvino-processor $flat 6 --openvino cpu "$plugin" ;;
  widths)
    for width in 16 24 32 48 64 96; do card $width 60; done ;;
  precision)
    for bits in f16 f32; do echo $bits; for width in 32 64; do card $width 60; done; done ;;
  rest)
    for pause in 0:40 100:40 1000:30 10000:10; do
      echo "after ${pause%:*} ms"; PROBE_IDLE_MS=${pause%:*} card 32 "${pause#*:}"
    done ;;
  webgpu)
    for model in $split $flat; do echo "$model"; web $model 18,32,64,96,160 12; done
    echo "processor"; ./accelerator_probe "$PWD/libonnxruntime.so" $split $flat 18,32,64,96,160 12 cpu ;;
  busy)
    # Another program that decodes on the same card without a pause.
    card 64 100000 >/dev/null 2>&1 &
    sleep 4; python3 phrases.py card-shared $flat 8 --openvino gpu "$plugin"; pkill -x accelerator_pro
    # Four programs that never leave the processor.
    for _ in 1 2 3 4; do timeout 60 sh -c 'while :; do :; done' & done
    python3 phrases.py card-busy-processor $flat 8 --openvino gpu "$plugin"
    python3 phrases.py processor-busy-processor $flat 4
    pkill -f 'while :; do :; done' ;;
esac 2>&1 | tee "data/$1.txt"
