"""Turn phrases into the raw inputs of Kokoro and Supertonic: prepare.py KOKORO SUPERTONIC OUTPUT."""

import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import unicodedata
import zipfile

PHRASES = {
    "short": "Sí.",
    "button": "Guardar como, botón.",
    "line": "El tren de las nueve sale del andén cuatro con quince minutos de demora.",
}
# Kokoro writes these joined sounds with a single symbol.
JOINED = {"a^ɪ": "I", "a^ʊ": "W", "e^ɪ": "A", "o^ʊ": "O", "ɔ^ɪ": "Y", "t^ʃ": "ʧ", "d^ʒ": "ʤ", "t^s": "ʦ", "d^z": "ʣ"}


# Write the numbers in the order of the tensor.
def write(path, kind, values):
    path.write_bytes(struct.pack(f"<{len(values)}{kind}", *values))


# Ask eSpeak for the phonemes and keep only the symbols of the model.
def kokoro_tokens(text, vocabulary):
    ipa = subprocess.check_output(["espeak-ng", "-q", "-v", "es-419", "--ipa", "--tie=^", text], text=True)
    ipa = " ".join(ipa.split())
    for source, symbol in JOINED.items():
        ipa = ipa.replace(source, symbol)
    ipa = ipa.replace("^", "").replace("-", "") + text[-1]
    missing = sorted({symbol for symbol in ipa if symbol not in vocabulary})
    print(text, "->", ipa, "| not in the model:", missing)
    return [vocabulary[symbol] for symbol in ipa if symbol in vocabulary]


# Read one voice of the archive without NumPy.
def kokoro_style(archive, voice, tokens):
    data = zipfile.ZipFile(archive).read(f"{voice}.npy")
    start = 10 + struct.unpack("<H", data[8:10])[0] + tokens * 256 * 4
    return struct.unpack("<256f", data[start:start + 1024])


kokoro, supertonic, output = map(Path, sys.argv[1:4])
vocabulary = json.loads((kokoro / "vocab.json").read_text())["vocab"]
indexer = json.loads((supertonic / "onnx__unicode_indexer.json").read_text())
style = json.loads((supertonic / "voice_styles__F1.json").read_text())
flat = lambda rows: [value for row in rows for column in row for value in column]
write(output / "supertonic.dp", "f", flat(style["style_dp"]["data"]))
write(output / "supertonic.ttl", "f", flat(style["style_ttl"]["data"]))
for name, phrase in PHRASES.items():
    tokens = kokoro_tokens(phrase, vocabulary)
    write(output / f"{name}.kokoro", "q", [0, *tokens, 0])
    write(output / f"{name}.style", "f", kokoro_style(kokoro / "voices.npz", "ef_dora", len(tokens)))
    text = re.sub(r"\s+", " ", unicodedata.normalize("NFKD", phrase))
    write(output / f"{name}.supertonic", "q", [indexer[ord(symbol)] for symbol in f"<es>{text}</es>"])
