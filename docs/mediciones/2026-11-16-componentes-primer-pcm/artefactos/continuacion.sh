#!/bin/bash
set -euo pipefail
raiz="$HOME/blindtext-f10-20261116.Dx6GJx"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
exec 9>"$HOME/verificar.cerrojo"
flock -n 9 || exit 75
cp "$raiz/espeak-f10.020/runner.py" "$raiz/evidencia/runner-inicial-60.py"
dpkg-query -W libespeak-ng1 libespeak-ng-dev > "$raiz/evidencia/paquetes-espeak.txt"
python3 -B "$raiz/runner-debian.py" --self-check > "$raiz/evidencia/trozos-debian-controles.log"
nice -n19 ionice -c3 timeout 600 python3 -B "$raiz/runner-debian.py" --exe "$raiz/bin/trozos" --dest "$raiz/evidencia/trozos-debian" > "$raiz/evidencia/trozos-debian.log" 2>&1
prefijo="$HOME/.local/opt/blindtext-pipewire-1.6.11"
export PATH="$prefijo/bin:$PATH" LD_LIBRARY_PATH="$prefijo/lib"
export SPA_PLUGIN_DIR="$prefijo/lib/spa-0.2" PIPEWIRE_MODULE_DIR="$prefijo/lib/pipewire-0.3"
export PIPEWIRE_CONFIG_DIR="$prefijo/share/pipewire" BLINDTEXT_AUDIO_QUANTUM=128
unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
for driver in driver-ajustado driver-trim; do
  cp "$raiz/audio-nulo-ajustado.sh" "$raiz/$driver/scripts/audio-nulo.sh"
  python3 - "$raiz/$driver/scripts/medir-primer-pcm.py" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
s = p.read_text().replace('o.get("info", {}).get("props", {})', 'o.get("info", {}).get("props", o.get("props", {}))')
p.write_text(s)
PY
done
mv "$raiz/evidencia/quantum-128-aplicado.log" "$raiz/evidencia/quantum-128-preflight-fallido.log"
cd "$raiz/driver-ajustado"
nice -n19 ionice -c3 timeout 660 sh scripts/audio-nulo.sh -- python3 -B scripts/medir-primer-pcm.py --componentes "$raiz/bin/base" "$raiz/bin/instrumentado" "$raiz/evidencia/quantum-128-aplicado" > "$raiz/evidencia/quantum-128-aplicado.log" 2>&1
cd "$raiz/driver-trim"
python3 -B scripts/pruebas-traza-componentes.py > "$raiz/evidencia/validador-trim-controles.log" 2>&1
nice -n19 ionice -c3 timeout 660 sh scripts/audio-nulo.sh -- python3 -B scripts/medir-primer-pcm.py --comparar-trim "$raiz/bin/instrumentado" "$raiz/bin/trim" "$raiz/evidencia/recorte-128" > "$raiz/evidencia/recorte-128.log" 2>&1
sha256sum "$raiz/bin/"* > "$raiz/evidencia/binarios-final.sha256"
printf 'comparaciones correctas y recorte terminados\n'
