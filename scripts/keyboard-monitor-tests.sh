#!/bin/sh
# checks the passive keyboard monitor in headless gnome and a disposable bus. Usage:
# scripts/keyboard-monitor-tests.sh --binario PATH [--salida LOG] the binary chooses the test; the
# script keeps compositor, bus and cleanup isolated.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

binary=
output_result=
internal=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario)
      [ "$#" -ge 2 ] || session_error "the path after --binario is missing"
      binary=$2
      shift 2
      ;;
    --salida)
      [ "$#" -ge 2 ] || session_error "the path after --salida is missing"
      output_result=$2
      shift 2
      ;;
    --interno)
      internal=1
      shift
      ;;
    --ayuda | -h)
      sed -n '2,4p' "$0"
      exit 0
      ;;
    *) session_error "unknown option: $1" ;;
  esac
done

[ "$(uname -s 2>/dev/null || true)" = Linux ] || session_error "this test only runs on Linux"
[ -n "$binary" ] || session_error "--binario PATH is missing"
[ -x "$binary" ] || session_error "the program does not exist or cannot be run: $binary"
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary") || session_error "the path of the program could not be resolved"
script_absolute=$directory_script/$(basename -- "$0")

if [ "$internal" -eq 0 ]; then
  command -v gnome-shell >/dev/null 2>&1 || session_error "gnome-shell is missing"
  command -v gdbus >/dev/null 2>&1 || session_error "gdbus is missing"
  command -v timeout >/dev/null 2>&1 || session_error "timeout is missing"
  if [ -n "$output_result" ]; then
    folder_output=$(CDPATH='' cd -- "$(dirname -- "$output_result")" 2>/dev/null && pwd) || session_error "the folder of --salida does not exist"
    output_result=$folder_output/$(basename -- "$output_result")
    session_output_apart "$output_result" "$binary" "$script_absolute"
  fi
  session_isolated_prepare monitor-teclado
  case "${BLINDTEXT_PRUEBA_CAPTURA:-}" in
    doble-simple|doble-rapido|doble-lento)
      # the session daemon must inherit this profile before activating dconf.
      DCONF_PROFILE=$XDG_RUNTIME_DIR/perfil-dconf
      GSETTINGS_BACKEND=dconf
      export DCONF_PROFILE GSETTINGS_BACKEND
      printf '%s\n' 'user-db:blindtext' >"$DCONF_PROFILE" || session_error "the private profile could not be created"
      ;;
  esac
  # pulseaudio uses this hint to look for x11 configuration during startup.
  unset SSH_CONNECTION SSH_CLIENT SSH_TTY
  # the daemon must inherit the private display for its activated services.
  export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland WAYLAND_DISPLAY=wayland-0
  if [ -n "$output_result" ]; then
    session_isolated_launch monitor-teclado timeout 100 "$script_absolute" --interno --binario "$binary" --salida "$output_result"
  else
    session_isolated_launch monitor-teclado timeout 100 "$script_absolute" --interno --binario "$binary"
  fi
  current_status=$?
  record_gnome=$XDG_RUNTIME_DIR/gnome-shell.log
  if [ "$current_status" -ne 0 ] && [ -f "$record_gnome" ]; then
    if [ -n "$output_result" ]; then
      {
        printf '\n--- end of the log of gnome-shell ---\n'
        cat "$record_gnome"
      } >>"$output_result"
    else
      printf '%s\n' '--- end of the log of gnome-shell ---' >&2
      tail -10 "$record_gnome" >&2
    fi
  fi
  if [ -n "$output_result" ]; then
    printf 'log saved in %s (code %s)\n' "$output_result" "$current_status"
  fi
  exit "$current_status"
fi

# runs inside the bus and the private directories prepared by the external mode.
[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || session_error "the private bus of the session is missing"
case "${XDG_RUNTIME_DIR:-}" in
  */blindtext-sesion-monitor-teclado.*/runtime) ;;
  *) session_error "the private runtime of the session is missing" ;;
esac
export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
case "${BLINDTEXT_PRUEBA_CAPTURA:-}" in
  doble-simple|doble-rapido|doble-lento)
    [ "${DCONF_PROFILE:-}" = "$XDG_RUNTIME_DIR/perfil-dconf" ] || session_error "the private dconf profile is missing"
    timeout 5 gsettings set org.gnome.desktop.peripherals.keyboard delay 500 || session_error "the private delay could not be set"
    reading_delay=$(timeout 5 gsettings get org.gnome.desktop.peripherals.keyboard delay) || session_error "the private delay could not be read"
    case "$reading_delay" in
      'uint32 500'|'500') ;;
      *) session_error "the delay that another process reads is not 500 ms" ;;
    esac
    ;;
esac
gnome_log=$XDG_RUNTIME_DIR/gnome-shell.log
gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$gnome_log" 2>&1 &
gnome_pid=$!

clear_gnome() {
  code_cleanup=$?
  trap - 0
  trap '' HUP INT TERM
  if kill -0 "$gnome_pid" 2>/dev/null; then
    kill -TERM "$gnome_pid" 2>/dev/null || true
    rounds=0
    while kill -0 "$gnome_pid" 2>/dev/null && [ "$rounds" -lt 20 ]; do
      sleep 0.1
      rounds=$((rounds + 1))
    done
    if kill -0 "$gnome_pid" 2>/dev/null; then
      kill -KILL "$gnome_pid" 2>/dev/null || true
    fi
  fi
  wait "$gnome_pid" 2>/dev/null || true
  exit "$code_cleanup"
}
trap clear_gnome 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

export WAYLAND_DISPLAY=wayland-0
# the D-Bus name appears before shell startup finishes.
startup_ready=0
attempts_startup=0
while [ "$attempts_startup" -lt 20 ]; do
  kill -0 "$gnome_pid" 2>/dev/null || {
    printf '%s\n' 'error: gnome-shell ended while starting' >&2
    exit 1
  }
  if grep -Fq 'GNOME Shell started' "$gnome_log"; then
    startup_ready=1
    break
  fi
  sleep 0.5
  attempts_startup=$((attempts_startup + 1))
done
[ "$startup_ready" -eq 1 ] || {
  printf '%s\n' 'error: gnome-shell did not confirm that it had started in 10 s' >&2
  exit 1
}
ready_state=0
attempts=0
while [ "$attempts" -lt 10 ]; do
  kill -0 "$gnome_pid" 2>/dev/null || {
    printf '%s\n' 'error: gnome-shell ended before publishing the monitor' >&2
    exit 1
  }
  if timeout 1 gdbus introspect --session \
    --dest org.freedesktop.a11y.Manager \
    --object-path /org/freedesktop/a11y/Manager >/dev/null 2>&1; then
    ready_state=1
    break
  fi
  sleep 0.5
  attempts=$((attempts + 1))
done
[ "$ready_state" -eq 1 ] || {
  printf '%s\n' 'error: gnome-shell did not publish org.freedesktop.a11y.Manager in time' >&2
  exit 1
}

if [ -n "$output_result" ]; then
  session_output_apart "$output_result" "$binary" "$script_absolute"
  timeout 60 "$binary" >"$output_result" 2>&1
else
  timeout 60 "$binary"
fi
