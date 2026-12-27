#!/usr/bin/env python3
"""Run the native macOS probe against official ONNX Runtime and split Daniela High."""
import argparse
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("onnx_runtime", type=Path)
parser.add_argument("voice_directory", type=Path)
args = parser.parse_args()
root = Path(__file__).resolve().parent
model = "es_AR-daniela-high"
voice = args.voice_directory
metadata = json.loads((voice / f"{model}.onnx.json").read_text())
for phrase in ("la βentˈana estˈa aβjˈeɾta.", "sˈi."):
    ids = [1, 0]
    for symbol in phrase:
        ids.extend(metadata["phoneme_id_map"][symbol])
        ids.append(0)
    ids.append(2)
    print(phrase, ids, metadata["audio"], metadata["inference"], flush=True)
    subprocess.run([
        root / "probe", args.onnx_runtime,
        voice / "transmision" / f"{model}.encoder.onnx",
        voice / "transmision" / f"{model}.decoder.onnx",
        *map(str, ids),
    ], check=True, env=dict(os.environ, ORT_DISABLE_TELEMETRY="1"))
