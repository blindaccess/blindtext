#!/bin/sh
# stays default and removes the active destination under isolated wireplumber.
set -eu
[ "$#" -eq 2 ] || { printf 'usage: pipewire-tracking-tests.sh ABSOLUTE_PROGRAM FREE_ABSOLUTE_DESTINATION\n' >&2; exit 2; }
case "$1:$2" in /*:/*) ;; *) printf 'error: absolute paths are needed\n' >&2; exit 2;; esac
[ -x "$1" ] && [ ! -e "$2" ] || { printf 'error: the program cannot be run or the destination is taken\n' >&2; exit 2; }
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
name_prefix=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
[ -d "$name_prefix/lib/spa-0.2" ] && [ -f "$name_prefix/share/pipewire/pipewire.conf" ] || exit 2
(
  PATH="$name_prefix/bin:$PATH"
  LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$name_prefix/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$name_prefix/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$name_prefix/share/pipewire"
  PYTHONDONTWRITEBYTECODE=1
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR PYTHONDONTWRITEBYTECODE
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  for reader_command in pw-cli pw-dump pw-cat wpctl wireplumber python3; do
    command -v "$reader_command" >/dev/null 2>&1 || { printf 'error: %s is missing\n' "$reader_command" >&2; exit 2; }
  done
  exec "$root/scripts/audio-null.sh" -- python3 -B "$root/scripts/pipewire-tracking-tests.py" "$1" "$2"
)
[ -f "$2/resultado.json" ] || { printf 'error: the tracking was not accepted\n' >&2; exit 1; }
