#!/bin/bash
set -euo pipefail
raiz="$HOME/blindtext-f10-20261116.Dx6GJx"
exec 9>"$HOME/verificar.cerrojo"
flock -n 9 || exit 75
prefijo="$HOME/.local/opt/blindtext-pipewire-1.6.11"
export PATH="$prefijo/bin:$PATH" LD_LIBRARY_PATH="$prefijo/lib"
export SPA_PLUGIN_DIR="$prefijo/lib/spa-0.2"
export PIPEWIRE_MODULE_DIR="$prefijo/lib/pipewire-0.3"
export PIPEWIRE_CONFIG_DIR="$prefijo/share/pipewire"
unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
cd "$raiz/driver"
case "${1:-}" in
  defecto) unset BLINDTEXT_AUDIO_QUANTUM ;;
  128|1024) export BLINDTEXT_AUDIO_QUANTUM="$1" ;;
  *) exit 64 ;;
esac
nice -n19 ionice -c3 timeout 660 sh scripts/audio-nulo.sh -- python3 -B scripts/medir-primer-pcm.py --componentes "$raiz/bin/base" "$raiz/bin/instrumentado" "$raiz/evidencia/quantum-$1" > "$raiz/evidencia/quantum-$1.log" 2>&1
printf 'medición %s terminada\n' "$1"
