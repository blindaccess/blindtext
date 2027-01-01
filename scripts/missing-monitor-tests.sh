#!/bin/sh
# tests five monitor-availability failures on a private bus. Usage: missing-monitor-tests.sh
# --binario PATH

set -u

error() {
  printf 'error: %s\n' "$1" >&2
  exit 2
}

[ "$(uname -s 2>/dev/null || true)" = Linux ] || error "this test only runs on Linux"

binary=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario)
      [ "$#" -ge 2 ] || error "the path after --binario is missing"
      binary=$2
      shift 2
      ;;
    --ayuda | -h)
      sed -n '2,3p' "$0"
      exit 0
      ;;
    *) error "unknown option: $1" ;;
  esac
done

[ -n "$binary" ] || error "--binario PATH is missing"
[ -x "$binary" ] && [ -f "$binary" ] || error "the program does not exist or cannot be run: $binary"
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary") || error "the path of the program could not be resolved"

python=$(command -v python3 2>/dev/null || true)
[ -n "$python" ] || error "python3 is missing"
python=$(CDPATH='' cd -- "$(dirname -- "$python")" && pwd)/$(basename -- "$python") || error "the path of python3 could not be resolved"
command -v timeout >/dev/null 2>&1 || error "timeout is missing"

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || error "the folder of the script could not be resolved"
script_python=$script_dir/probe-monitor-missing.py
[ -f "$script_python" ] || error "probe-monitor-missing.py is missing next to the launcher"

lib_session=$script_dir/lib/session-isolated.sh
[ -r "$lib_session" ] || error "scripts/lib/session-isolated.sh was not found"
# shellcheck source=lib/session-isolated.sh
. "$lib_session"

session_isolated_prepare monitor-teclado
session_isolated_launch monitor-teclado timeout 40 "$python" "$script_python" --binario "$binary"
