#!/usr/bin/env bash
# Go round the voices of the BlindText folder with the key that changes them.
# Usage: check-voice-key.sh <repository> <new output folder> [folder with voices]
# Without real voices there is only one, which lacks its language. With them, `BLINDTEXT_LIBRARIES` names
# the folder with the libraries that the package installs.
set -euo pipefail
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/last.speech"
export VOICE_PRESSES=3 VOICE_COPIES="$output"
lab=$(mktemp -d "$output/lab.XXXX")
home=$lab/home
mkdir -p "$home/BlindText/half" "$home/.config" "$home/.local/lib"
printf 'name=Half\nlanguage=Nowhere\n' >"$home/BlindText/half/voice.info"
if [ -n "${3:-}" ]; then
    cp -R -- "$3"/. "$home/BlindText/"
    ln -s "${BLINDTEXT_LIBRARIES:?}" "$home/.local/lib/blindtext"
    python3 -I - "$home/BlindText" >"$lab/voices" <<'PY'
import json
from pathlib import Path
import re
import sys

# The name of each voice as the reader says it, in the same way as it looks for them.
for card in Path(sys.argv[1]).rglob("*.onnx.json"):
    data = json.loads(card.read_text(encoding="utf-8"))
    file = card.name.removesuffix(".onnx.json")
    parts = file.split("-")
    name = parts[1] if len(parts) == 3 and "_" in parts[0] else file
    speakers = data.get("speaker_id_map") or {}
    if file == "es_AR-daniela-high":
        # after Daniela comes her mix with eSpeak
        print("Daniela\nmixta")
    elif data.get("num_speakers", 1) < 2:
        print(name)
    else:
        for speaker in sorted(speakers, key=speakers.get)[:8]:
            print(name, speaker)
for package in Path(sys.argv[1]).rglob("*.zip"):
    if found := re.search(r"-voice-[^-]+-([^-]+)", package.name):
        print(found[1])
PY
    export VOICE_INVENTORY="$lab/voices"
    # the whole turn has eSpeak, the half voice and the ones of the folder, and then the first one again
    VOICE_PRESSES=$(($(wc -l <"$lab/voices") + 3))
fi
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/reader" <<WRAPPER
#!/usr/bin/env bash
export HOME="$home" XDG_CONFIG_HOME="$home/.config" XDG_DATA_HOME="$home/.local/share"
exec "${READER:-$code/target/debug/blindtext}" "\$@"
WRAPPER
chmod +x "$lab/reader"
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
from pathlib import Path
import shutil
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")
KEY_0 = 0x30


# Press the key and wait for the voice, keeping what each reader has said when it leaves its place.
def steps(fifo, steps_file, _interval_ms):
    copies = Path(os.environ["VOICE_COPIES"])
    said = Path(os.environ["BLINDTEXT_REGISTRAR_DICHOS"])
    driver.wait_until_ready(2500)
    for press in range(int(os.environ["VOICE_PRESSES"])):
        driver.note(steps_file, f"press-{press}")
        driver.with_reader(fifo, KEY_0)
        driver.wait_until_ready(4500)
        if said.exists():
            shutil.move(f"{said}.times", copies / f"{press:02}.speech.times")
            shutil.move(said, copies / f"{press:02}.speech")
    driver.note(steps_file, "close")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY
# each press waits four and a half seconds, and the rest is the start, the end and a slow computer
timeout -k 10s "$((60 + VOICE_PRESSES * 6))s" "$lab/measure-text.sh" --modo pasos --tecla-lector insert --binario "$lab/reader" \
    --salida "$lab/live" >"$lab/live.log" 2>&1 || { tail -5 "$lab/live.log"; exit 1; }
rm -rf -- "$home/BlindText"
cat "$output"/*.speech | cut -f2- | tee "$output/said.txt"
cat "$home/.config/blindtext/config.toml" 2>/dev/null || true
# A reader that fails while it closes has said the same.
grep -Fxq 0 "$lab/live.estado"
# Each reader left its own record, and the names of the files follow the order of the presses.
cat "$output"/*.speech.times >"$output/said.times"
check=voice-key
[ -n "${3:-}" ] || check=voice-key-alone
python3 -I "$code/scripts/acceptance/lib/judge.py" "$check" "$output/said" "$lab/live"
