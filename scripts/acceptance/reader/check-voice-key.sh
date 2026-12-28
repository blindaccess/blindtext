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
    # the whole turn has eSpeak, the half voice and each speaker, and then the first one again
    VOICE_PRESSES=$(python3 -I - "$home/BlindText" <<'PY'
import json
from pathlib import Path
import sys

folder, turn = Path(sys.argv[1]), 2
for card in folder.rglob("*.onnx.json"):
    speakers = json.loads(card.read_text(encoding="utf-8")).get("num_speakers", 1)
    # after Daniela comes her mix with eSpeak
    turn += min(speakers, 8) + (card.name == "es_AR-daniela-high.onnx.json")
turn += len([path for path in folder.rglob("*.zip") if "-voice-" in path.name])
print(turn + 1)
PY
)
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
timeout -k 10s 220s "$lab/measure-text.sh" --modo pasos --tecla-lector insert --binario "$lab/reader" \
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
