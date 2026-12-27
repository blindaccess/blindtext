#!/bin/bash
set -euo pipefail
raiz="$HOME/blindtext-f10-20261116.Dx6GJx"
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
exec 9>"$HOME/verificar.cerrojo"
flock -n 9 || exit 75
mkdir "$raiz/trim" "$raiz/driver-trim" "$raiz/compilacion-trim"
cp -a "$raiz/traza/." "$raiz/trim/"
tar -xzf "$raiz/blindtext-f10-driver-trim.tar.gz" -C "$raiz/driver-trim"
cd "$raiz/trim"
patch -p1 < "$raiz/trim.patch" > "$raiz/evidencia/aplicar-trim.log"
export CARGO_TARGET_DIR="$raiz/compilacion-trim/target"
nice -n19 ionice -c3 timeout 900 cargo build --locked --release -p pruebas_extremo_a_extremo --example primer_pcm > "$raiz/evidencia/build-trim.log" 2>&1
cp "$CARGO_TARGET_DIR/release/examples/primer_pcm" "$raiz/bin/trim"
nice -n19 ionice -c3 timeout 300 cargo test --locked -p infraestructura_voz recorte > "$raiz/evidencia/recorte-pruebas.log" 2>&1
sha256sum "$raiz/bin/trim" > "$raiz/evidencia/bin-trim.sha256"
cd "$raiz/espeak-f10.020"
cp "$raiz/runner.py" runner.py
nice -n19 ionice -c3 cc -std=c11 -O2 -Wall -Wextra -Werror -Wformat=2 sonda.c -lespeak-ng -o "$raiz/bin/trozos" > "$raiz/evidencia/build-trozos.log" 2>&1
python3 -B runner.py --self-check > "$raiz/evidencia/trozos-controles.log"
nice -n19 ionice -c3 timeout 600 python3 -B runner.py --exe "$raiz/bin/trozos" --dest "$raiz/evidencia/trozos" > "$raiz/evidencia/trozos.log" 2>&1
prefijo="$HOME/.local/opt/blindtext-pipewire-1.6.11"
export PATH="$prefijo/bin:$PATH" LD_LIBRARY_PATH="$prefijo/lib"
export SPA_PLUGIN_DIR="$prefijo/lib/spa-0.2" PIPEWIRE_MODULE_DIR="$prefijo/lib/pipewire-0.3"
export PIPEWIRE_CONFIG_DIR="$prefijo/share/pipewire" BLINDTEXT_AUDIO_QUANTUM=128
unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
cp "$raiz/audio-nulo-ajustado.sh" "$raiz/driver-trim/scripts/audio-nulo.sh"
cp -a "$raiz/driver" "$raiz/driver-ajustado"
cp "$raiz/audio-nulo-ajustado.sh" "$raiz/driver-ajustado/scripts/audio-nulo.sh"
cd "$raiz/driver-ajustado"
nice -n19 ionice -c3 timeout 660 sh scripts/audio-nulo.sh -- python3 -B scripts/medir-primer-pcm.py --componentes "$raiz/bin/base" "$raiz/bin/instrumentado" "$raiz/evidencia/quantum-128-aplicado" > "$raiz/evidencia/quantum-128-aplicado.log" 2>&1
cd "$raiz/driver-trim"
python3 -B scripts/pruebas-traza-componentes.py > "$raiz/evidencia/validador-trim-controles.log" 2>&1
nice -n19 ionice -c3 timeout 660 sh scripts/audio-nulo.sh -- python3 -B scripts/medir-primer-pcm.py --comparar-trim "$raiz/bin/instrumentado" "$raiz/bin/trim" "$raiz/evidencia/recorte-128" > "$raiz/evidencia/recorte-128.log" 2>&1
printf 'trim, controles C y ABBA de recorte terminados\n'
