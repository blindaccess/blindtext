#!/bin/bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
raiz="$HOME/blindtext-f10-20261116.Dx6GJx"
exec 9>"$HOME/verificar.cerrojo"
flock -n 9 || exit 75
cp -a "$raiz/base/." "$raiz/traza/"
cd "$raiz/traza"
patch -p1 < "$raiz/traza.patch" > "$raiz/evidencia/aplicar-traza.log"
mkdir "$raiz/compilacion-traza"
export CARGO_TARGET_DIR="$raiz/compilacion-traza/target"
nice -n19 ionice -c3 timeout 900 cargo build --locked --release -p pruebas_extremo_a_extremo --example primer_pcm > "$raiz/evidencia/build-traza.log" 2>&1
cp "$CARGO_TARGET_DIR/release/examples/primer_pcm" "$raiz/bin/instrumentado"
sha256sum "$raiz/bin/instrumentado" > "$raiz/evidencia/bin-traza.sha256"
printf 'instrumentado compilado\n'
