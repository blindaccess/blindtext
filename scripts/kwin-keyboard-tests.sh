#!/bin/sh
# double-tap and repeat test in kwin, with private bus and socket; does not touch host input.
set -u
directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"
binary=
output_result=
internal=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) [ "$#" -ge 2 ] || session_error "the program is missing"; binary=$2; shift 2 ;;
    --salida) [ "$#" -ge 2 ] || session_error "the output is missing"; output_result=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    *) session_error "usage: kwin-keyboard-tests.sh --binario PATH [--salida LOG]" ;;
  esac
done
case "$binary" in /*) [ -x "$binary" ] || session_error "the program cannot be run" ;; *) session_error "the program has to be an absolute path" ;; esac
case "${BLINDTEXT_PRUEBA_CAPTURA:-}" in doble-simple|doble-rapido|doble-lento|repeticion) ;; *) session_error "missing scenario: doble-simple, doble-rapido, doble-lento or repeticion" ;; esac
[ -z "$output_result" ] || session_output_apart "$output_result" "$binary" "$directory_script/$(basename -- "$0")"
if [ "$internal" -eq 0 ]; then
  for reader_command in kwin_wayland wayland-scanner pkg-config cc python3 timeout setpriv; do
    command -v "$reader_command" >/dev/null 2>&1 || session_error "$reader_command is missing"
  done
  pkg-config --exists wayland-client || session_error "the development files of libwayland-client are missing"
  session_isolated_prepare monitor-teclado
  export XDG_CURRENT_DESKTOP=KDE GDK_BACKEND=wayland WAYLAND_DISPLAY=blindtext-kwin BLINDTEXT_KWIN_PRIVADO=1
  script_absolute=$directory_script/$(basename -- "$0")
  source_code=0
  if [ -n "$output_result" ]; then
    session_isolated_launch kwin-teclado timeout 100 "$script_absolute" --interno --binario "$binary" >"$output_result" 2>&1 || source_code=$?
    printf 'log saved in %s (code %s)\n' "$output_result" "$source_code"
  else
    session_isolated_launch kwin-teclado timeout 100 "$script_absolute" --interno --binario "$binary" || source_code=$?
  fi
  exit "$source_code"
fi
case "$XDG_RUNTIME_DIR" in */blindtext-sesion-monitor-teclado.*/runtime) ;; *) session_error "the runtime is not private" ;; esac
[ "${BLINDTEXT_KWIN_PRIVADO:-}" = 1 ] || session_error "the private marker is missing"
[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || session_error "the private bus is missing"
# --interno can also be invoked directly: validate all directories before writing.
python3 - <<'GUARD' || session_error "the configuration folders are not private"
import os
import stat
from pathlib import Path
runtime = Path(os.environ['XDG_RUNTIME_DIR'])
base = runtime.parent
if not runtime.is_absolute() or runtime.resolve(strict=True) != runtime:
    raise SystemExit(2)
for file_path in (base, runtime):
    project_data = file_path.stat()
    if not file_path.is_dir() or project_data.st_uid != os.geteuid() or stat.S_IMODE(project_data.st_mode) != 0o700:
        raise SystemExit(2)
for variable, object_name in [('XDG_CONFIG_HOME', 'config'), ('XDG_CACHE_HOME', 'cache'),
                         ('XDG_DATA_HOME', 'data'), ('XDG_STATE_HOME', 'state')]:
    file_path = Path(os.environ.get(variable, ''))
    if file_path != base / object_name or file_path.resolve(strict=True) != file_path or not file_path.is_dir():
        raise SystemExit(2)
    if file_path.stat().st_uid != os.geteuid():
        raise SystemExit(2)
for object_name in ('kcminputrc', 'kxkbrc'):
    file_path = base / 'config' / object_name
    if file_path.is_symlink():
        raise SystemExit(2)
    if file_path.exists():
        project_data = file_path.stat()
        if not file_path.is_file() or project_data.st_uid != os.geteuid() or project_data.st_nlink != 1:
            raise SystemExit(2)
GUARD
unset SSH_CONNECTION SSH_CLIENT SSH_TTY DISPLAY WAYLAND_SOCKET
export WAYLAND_DISPLAY=blindtext-kwin GDK_BACKEND=wayland
cat > "$XDG_CONFIG_HOME/kcminputrc" <<'CONFIG'
[Keyboard]
RepeatDelay=500
RepeatRate=25
KeyRepeat=repeat
CONFIG
cat > "$XDG_CONFIG_HOME/kxkbrc" <<'CONFIG'
[Layout]
Use=true
LayoutList=us
CONFIG
# test-protocol bindings; all artifacts stay in disposable runtime.
wayland-scanner client-header "$directory_script/support/fake-input.xml" "$XDG_RUNTIME_DIR/fake-input-client-protocol.h" || exit 1
wayland-scanner private-code "$directory_script/support/fake-input.xml" "$XDG_RUNTIME_DIR/fake-input-protocol.c" || exit 1
# shellcheck disable=SC2046 # pkg-config gives several options
cc -std=c11 -Wall -Wextra -Werror -I"$XDG_RUNTIME_DIR" "$directory_script/support/inject-kwin.c" "$XDG_RUNTIME_DIR/fake-input-protocol.c" $(pkg-config --cflags --libs wayland-client) -o "$XDG_RUNTIME_DIR/inyectar-kwin" || exit 1
# These options belong only to the disposable compositor. no_new_privs prevents acquiring
# cap_sys_nice from the executable and allows validating its identity in procfs. The installed
# binary and the reader's identity check are not modified.
KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 setpriv --no-new-privs kwin_wayland --virtual --width 1024 --height 768 --socket blindtext-kwin >"$XDG_RUNTIME_DIR/kwin.log" 2>&1 &
BLINDTEXT_KWIN_PID=$!
export BLINDTEXT_KWIN_PID
# shellcheck disable=SC2329 # the trap calls it
clear_kwin() {
  kill "$BLINDTEXT_KWIN_PID" 2>/dev/null || true
  rounds=0
  while kill -0 "$BLINDTEXT_KWIN_PID" 2>/dev/null && [ "$rounds" -lt 20 ]; do
    sleep 0.1
    rounds=$((rounds + 1))
  done
  kill -KILL "$BLINDTEXT_KWIN_PID" 2>/dev/null || true
  wait "$BLINDTEXT_KWIN_PID" 2>/dev/null || true
}
trap clear_kwin 0
attempts=0
while [ ! -S "$XDG_RUNTIME_DIR/blindtext-kwin" ] && kill -0 "$BLINDTEXT_KWIN_PID" 2>/dev/null && [ "$attempts" -lt 150 ]; do
  sleep 0.05
  attempts=$((attempts + 1))
done
[ -S "$XDG_RUNTIME_DIR/blindtext-kwin" ] || { cat "$XDG_RUNTIME_DIR/kwin.log"; exit 1; }
chmod 600 "$XDG_RUNTIME_DIR/blindtext-kwin" || exit 1
# rejections before connecting: neither another socket nor an inherited fd can replace one's own.
code_guard=0
"$XDG_RUNTIME_DIR/inyectar-kwin" /tmp/blindtext-socket-ajeno >"$XDG_RUNTIME_DIR/guard-ajeno.log" 2>&1 || code_guard=$?
[ "$code_guard" -eq 2 ] || exit 1
code_guard=0
WAYLAND_SOCKET=0 "$XDG_RUNTIME_DIR/inyectar-kwin" "$XDG_RUNTIME_DIR/blindtext-kwin" >"$XDG_RUNTIME_DIR/guard-fd.log" 2>&1 || code_guard=$?
[ "$code_guard" -eq 2 ] || exit 1
printf '%s\n' 'the injector refuses another socket and an inherited descriptor without connecting'
export BLINDTEXT_INYECTOR_KWIN="$XDG_RUNTIME_DIR/inyectar-kwin" BLINDTEXT_SONDA_EVENTOS="$binary" BLINDTEXT_GTK_HELPER="$directory_script/probe-gtk-keyboard.py"
printf 'version of the program: '
QT_QPA_PLATFORM=offscreen timeout 5 kwin_wayland --version
source_code=0
python3 "$directory_script/kwin-doubletap-probe.py" || source_code=$?
if [ "$source_code" -ne 0 ]; then tail -40 "$XDG_RUNTIME_DIR/kwin.log"; fi
exit "$source_code"
