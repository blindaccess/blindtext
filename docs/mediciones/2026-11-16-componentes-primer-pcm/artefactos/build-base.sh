#!/bin/bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
raiz="$HOME/blindtext-f10-20261116.Dx6GJx"
exec 9>"$HOME/verificar.cerrojo"
flock -n 9 || exit 75
cd "$raiz/base"
export CARGO_TARGET_DIR="$raiz/compilacion-base/target"
mkdir "$raiz/compilacion-base"
rustc --version > "$raiz/evidencia/toolchain.txt"
nice -n19 ionice -c3 timeout 900 cargo build --locked --release -p pruebas_extremo_a_extremo --example primer_pcm > "$raiz/evidencia/build-base.log" 2>&1
cp "$CARGO_TARGET_DIR/release/examples/primer_pcm" "$raiz/bin/base"
sha256sum "$raiz/bin/base" > "$raiz/evidencia/bin-base.sha256"
nice -n19 ionice -c3 timeout 600 cargo test --locked -p banco_latencia -p concurrencia -p infraestructura_atspi > "$raiz/evidencia/revision-claude.log" 2>&1
printf 'base y pruebas nativas terminadas\n'
