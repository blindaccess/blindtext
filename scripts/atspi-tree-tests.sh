#!/bin/sh
# Real test of `blindtext diagnostico arbol` (the local mirror, f06) against a headless GNOME
# session on Wayland, with a GTK4 and a GTK3 application. Linux only. It brings everything up on a
# throwaway session bus, with a deadline, and kills it on exit.
#
# Usage: scripts/atspi-tree-tests.sh [--segundos N] [--salida FILE] [--binario PATH]
# [--prefijo-atspi DIR] [--argumentos "options of diagnostico arbol"] [--congelar N]
# [--p2p-apagado] [--espera-gnome N] [--vida N] [--intentos N] [--tardias] [--aplicacion
# "COMMAND"]... [--sin-gtk] [--espera-lector N] [--reiniciar-registro N] [--matar-bus N]. With
# --orden foco|eventos it runs `blindtext diagnostico foco` (or eventos) instead of `arbol`;
# --segundos and --argumentos work the same way. With --testigo-desregistro an independent
# dbus-monitor records the DeregisterEvent calls that pass through the bus in the notes output. With
# --argumentos it passes those options to `blindtext diagnostico arbol` (for example "--viajes
# 200"). With --congelar N it stops (SIGSTOP) the GTK3 application N seconds after starting, to test
# the deadline. With --vida N the GTK applications close by themselves after N seconds: it checks
# that they are removed from the mirror. With --tardias the applications start after the reader: it
# tests live additions (the desktop's children-changed and Socket.Available) instead of the initial
# discovery. With --aplicacion "COMMAND" it also launches that application (repeatable; setsid,
# deadline, log in $XDG_RUNTIME_DIR/extra-N.log) and it respects --tardias. With --sin-gtk the two
# test GTK applications are not launched. With --espera-lector N it waits N seconds (3 by default)
# between launching the applications and launching the reader: it lets a huge Firefox page finish
# loading before the reader discovers the application. With --reiniciar-registro N it kills
# (SIGKILL) at-spi2-registryd of the throwaway session N seconds after launching the reader, and
# reactivates it with a Ping (the bus starts it on demand): it checks that the reader recovers when
# the registry announces Socket.Available (events are registered again and applications are
# rediscovered). With --matar-bus N it kills (SIGKILL) the accessibility bus's dbus-daemon of the
# throwaway session N seconds after launching the reader, waits 2 s and asks the session bus for
# GetAddress (what any client would do): it tests f04.024, that the reader detects the loss and
# reconnects (lines lost_bus and reconnected_bus, counters in the service line). The notes say which
# one is still alive. With --p2p-apagado it exports ATSPI_DISABLE_P2P=1 in the throwaway session.
# With --prefijo-atspi it uses the AT-SPI installed there (lib and share) instead of the system's.
#
# Steps: dbus-run-session, headless gnome-shell, blindtext diagnostico eventos, a GTK4 application
# and a GTK3 one from scripts/test-application-gtk.py. No DISPLAY.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh" || exit 2
seconds=15
output_result=
binary=
name_prefix=
preactivate=0
call_arguments=
freeze=
p2p_off=0
wait_gnome=10
life=
attempts=4
internal=0
delayed_items=0
without_gtk=0
wait_reader=3
restart_record=
kill_bus=
order=arbol
witness=0
# Commands for --aplicacion, one per line.
applications=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --segundos) seconds=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --prefijo-atspi) name_prefix=$2; shift 2 ;;
    --argumentos) call_arguments=$2; shift 2 ;;
    --congelar) freeze=$2; shift 2 ;;
    --p2p-apagado) p2p_off=1; shift ;;
    --espera-gnome) wait_gnome=$2; shift 2 ;;
    --intentos) attempts=$2; shift 2 ;;
    --vida) life=$2; shift 2 ;;
    --preactivar) preactivate=1; shift ;;
    --interno) internal=1; shift ;;
    --tardias) delayed_items=1; shift ;;
    --sin-gtk) without_gtk=1; shift ;;
    --reiniciar-registro) restart_record=$2; shift 2 ;;
    --matar-bus) kill_bus=$2; shift 2 ;;
    --espera-lector) wait_reader=$2; shift 2 ;;
    --orden) order=$2; shift 2 ;;
    --testigo-desregistro) witness=1; shift ;;
    --aplicaciones-internas) applications=$2; shift 2 ;;
    --aplicacion) applications="${applications:+$applications
}$2"; shift 2 ;;
    --ayuda | -h) sed -n "2,26p" "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
case "$wait_reader" in '' | *[!0-9]*) echo "error: --espera-lector needs an integer" >&2; exit 2 ;; esac
case "$attempts" in '' | *[!0-9]* | ???*) echo "error: --intentos needs an integer of up to two digits" >&2; exit 2 ;; esac
case "$seconds" in '' | *[!0-9]*) echo "error: --segundos needs an integer" >&2; exit 2 ;; esac
[ -z "$freeze" ] || [ "$without_gtk" -eq 0 ] || { echo "error: --congelar stops the gtk3 application, which --sin-gtk leaves out" >&2; exit 2; }
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }

if [ "$internal" -eq 0 ]; then
  # The folder of the session is removed at the end, so the output is not there.
  [ -n "$output_result" ] || output_result="$PWD/arbol-atspi-salida.txt"
  # without its folder the name would be one of the root
  output_folder=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd) || exit 2
  output_absolute="$output_folder/$(basename -- "$output_result")"
  binary_folder=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd) || exit 2
  binary_absolute="$binary_folder/$(basename -- "$binary")"
  for written in "$output_absolute" "$output_absolute.notas"; do
    session_output_apart "$written" "$binary_absolute" "$0" "$directory_script/test-application-gtk.py" \
      "$directory_script/lib/session-isolated.sh"
  done
  session_output_apart "$output_absolute.notas" "$output_absolute"
  base=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-arbol.XXXXXXXX") || exit 2
  chmod 700 "$base"
  mkdir "$base/runtime" && chmod 700 "$base/runtime"
  # The report and the notes are only the ones of this run.
  : >"$output_absolute" && : >"$output_absolute.notas" || exit 2
  if [ -n "$name_prefix" ]; then
    export LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export XDG_DATA_DIRS="$name_prefix/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  fi
  # gnome-shell headless sometimes does not serve AT-SPI for the whole session (measured: about one
  # run in two on the VM): if the command did not see gnome-shell respond, the whole session is
  # repeated.
  attempt=1
  while :; do
    # dconf-service is activated by the bus and inherits this environment: without XDG_CONFIG_HOME
    # here, gsettings would write to the user's real dconf (fixed 2026-11-06).
    # An option goes only when it is asked for.
    set --
    [ "$preactivate" -ne 1 ] || set -- "$@" --preactivar
    [ -z "$freeze" ] || set -- "$@" --congelar "$freeze"
    [ "$p2p_off" -ne 1 ] || set -- "$@" --p2p-apagado
    [ "$delayed_items" -ne 1 ] || set -- "$@" --tardias
    [ "$without_gtk" -ne 1 ] || set -- "$@" --sin-gtk
    [ "$witness" -ne 1 ] || set -- "$@" --testigo-desregistro
    env -u DISPLAY -u AT_SPI_BUS_ADDRESS XDG_RUNTIME_DIR="$base/runtime" XDG_CONFIG_HOME="$base/runtime/config" \
      XDG_CACHE_HOME="$base/runtime/cache" GSETTINGS_BACKEND=dconf \
      timeout $((seconds + 90)) dbus-run-session -- "$0" --interno --segundos "$seconds" \
      --salida "$output_absolute" --binario "$binary_absolute" --argumentos "$call_arguments" "$@" --orden "$order" ${restart_record:+--reiniciar-registro "$restart_record"} ${kill_bus:+--matar-bus "$kill_bus"} --espera-gnome "$wait_gnome" --espera-lector "$wait_reader" ${life:+--vida "$life"} --aplicaciones-internas "$applications"
    current_status=$?
    # Only `arbol` lists gnome-shell (clutter) and allows seeing whether it responded: the others
    # are not repeated.
    if grep -q 'toolkit=clutter' "$output_absolute" 2>/dev/null || [ "$attempt" -ge "$attempts" ] || [ "$order" != arbol ]; then
      break
    fi
    echo "notice: gnome-shell did not answer at-spi in attempt $attempt of $attempts; the session is repeated" >&2
    attempt=$((attempt + 1))
    : >"$output_absolute"
    : >"$output_absolute.notas"
    sleep 2
  done
  echo "attempts: $attempt" >>"$output_absolute.notas"
  rm -rf "$base" 2>/dev/null
  if [ -s "$output_absolute" ]; then
    echo "output saved in $output_absolute (code $current_status)"
  else
    echo "error: the session ended without a diagnostic (code $current_status)" >&2
    [ "$current_status" -ne 0 ] || current_status=1
  fi
  exit "$current_status"
fi

# From here it runs inside dbus-run-session.
groups=
# shellcheck disable=SC2329 # the trap calls it
clean_up() {
  trap '' HUP INT TERM
  for object_group in $groups; do
    /bin/kill -TERM -- "-$object_group" 2>/dev/null
  done
  sleep 1
  for object_group in $groups; do
    /bin/kill -KILL -- "-$object_group" 2>/dev/null
  done
}
trap clean_up 0
trap 'exit 143' HUP INT TERM

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
# The configuration (dconf) stays inside the throwaway session: it does not touch the user's.
mkdir -p "$XDG_RUNTIME_DIR/config" "$XDG_RUNTIME_DIR/cache" "$XDG_RUNTIME_DIR/data"
export XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config" XDG_CACHE_HOME="$XDG_RUNTIME_DIR/cache"
unset DISPLAY
if [ "$preactivate" -eq 1 ]; then
  gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>>"$XDG_RUNTIME_DIR/gsettings.log"
fi

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"

anticipated=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$anticipated" -lt 200 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; tail -5 "$XDG_RUNTIME_DIR/gnome-shell.log" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
# gnome-shell takes time to serve AT-SPI after opening the Wayland socket.
sleep "$wait_gnome"
{
  echo "--- at-spi in use"
  pgrep -a -f 'at-spi' | while read -r pid remainder; do
    echo "$remainder -> $(readlink "/proc/$pid/exe" 2>/dev/null)"
  done
} >>"$output_result.notas"

[ "$p2p_off" -eq 0 ] || export ATSPI_DISABLE_P2P=1

# Launches the two GTK applications, which live longer than the command unless --vida is used;
# launches each --aplicacion in its own group, to kill it entirely on exit.
launch_extras() {
  [ -n "$applications" ] || return 0
  number=0
  printf '%s\n' "$applications" >"$XDG_RUNTIME_DIR/extras.lista"
  while IFS= read -r reader_command; do
    [ -n "$reader_command" ] || continue
    number=$((number + 1))
    setsid timeout $((seconds + 40)) sh -c "$reader_command" >"$XDG_RUNTIME_DIR/extra-$number.log" 2>&1 &
    groups="$groups $!"
    echo "extra application $number: $reader_command" >>"$output_result.notas"
    sleep 2
  done <"$XDG_RUNTIME_DIR/extras.lista"
}

gtk3=
frozen=
launch_applications() {
  launch_extras
  [ "$without_gtk" -eq 0 ] || return 0
  setsid timeout $((seconds + 20)) python3 "$directory_script/test-application-gtk.py" 4 "${life:-$((seconds + 15))}" >"$XDG_RUNTIME_DIR/gtk4.log" 2>&1 &
  groups="$groups $!"
  sleep 2
  setsid timeout $((seconds + 20)) python3 "$directory_script/test-application-gtk.py" 3 "${life:-$((seconds + 15))}" >"$XDG_RUNTIME_DIR/gtk3.log" 2>&1 &
  gtk3=$!
  groups="$groups $gtk3"
}

launch_diagnostic() {
  # shellcheck disable=SC2086
  setsid timeout $((seconds + 30)) "$binary" diagnostico "$order" --segundos "$seconds" $call_arguments >"$output_result" 2>&1 &
  diagnostics=$!
  groups="$groups $diagnostics"
}

if [ "$witness" -eq 1 ]; then
  # Independent witness of the reader: the DeregisterEvent calls that pass through the bus.
  timeout $((seconds + 20)) dbus-monitor --address "unix:path=$XDG_RUNTIME_DIR/at-spi/bus" \
    "type='method_call',interface='org.a11y.atspi.Registry',member='DeregisterEvent'" >"$XDG_RUNTIME_DIR/monitor-desregistro.log" 2>&1 &
  sleep 1
fi

if [ "$delayed_items" -eq 1 ]; then
  # The reader first: the applications have to arrive as live additions.
  launch_diagnostic
  sleep "$wait_reader"
  launch_applications
  echo "applications started after the reader" >>"$output_result.notas"
else
  # Applications first: the mirror finds them on discovery.
  launch_applications
  sleep "$wait_reader"
  launch_diagnostic
fi
if [ -n "$freeze" ] && [ -n "$gtk3" ]; then
  sleep "$freeze"
  # It stops the gtk3 Python process of this run, not the `timeout` that wraps it.
  frozen=$(pgrep -P "$gtk3") || { echo "error: the gtk3 application is gone" >&2; exit 1; }
  kill -STOP "$frozen" || { echo "error: the gtk3 application could not be stopped" >&2; exit 1; }
  # the note is only of an application that is stopped while the diagnostic still asks
  state=
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    state=$(sed 's/^.*) //; s/ .*//' "/proc/$frozen/stat" 2>/dev/null)
    [ "$state" != T ] || break
    sleep 0.1
  done
  [ "$state" = T ] || { echo "error: the gtk3 application did not stop" >&2; exit 1; }
  kill -0 "$diagnostics" 2>/dev/null || { echo "error: the diagnostic ended before the application was frozen" >&2; exit 1; }
  echo "gtk3 application frozen after $freeze s" >>"$output_result.notas"
fi

stopped=
if [ -n "$restart_record" ]; then
  # Independent witness of the reader: which Socket signals go through the accessibility bus.
  timeout $((seconds + 10)) dbus-monitor --address "unix:path=$XDG_RUNTIME_DIR/at-spi/bus" \
    "type='signal',interface='org.a11y.atspi.Socket'" >"$XDG_RUNTIME_DIR/monitor-socket.log" 2>&1 &
  sleep "$restart_record"
  # Only this session's registry: it is recognized by its XDG_RUNTIME_DIR.
  for pid in $(pgrep -f at-spi2-registryd); do
    if tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"; then
      /bin/kill -KILL "$pid" 2>/dev/null && stopped="$stopped $pid" &&
        echo "registry $pid killed after $restart_record s" >>"$output_result.notas"
    fi
  done
  [ -n "$stopped" ] || { echo "error: the registry of this session could not be stopped" >&2; exit 1; }
  sleep 2
  # The bus reactivates it on the first request for its name, as any client would.
  busctl --address="unix:path=$XDG_RUNTIME_DIR/at-spi/bus" call org.a11y.atspi.Registry \
    /org/a11y/atspi/accessible/root org.freedesktop.DBus.Peer Ping >>"$output_result.notas" 2>&1
  sleep 3
  {
    echo "--- registry after it was killed"
    pgrep -a -f at-spi2-registryd
    echo "--- Socket signals that the witness saw (all, with their senders)"
    grep -A6 'member=Available' "$XDG_RUNTIME_DIR/monitor-socket.log"
  } >>"$output_result.notas"
fi

if [ -n "$kill_bus" ]; then
  stopped=
  sleep "$kill_bus"
  {
    echo "--- at-spi processes before the bus is killed"
    pgrep -a -f 'at-spi|accessibility.conf'
  } >>"$output_result.notas"
  # Only this session's bus: it is recognized by its XDG_RUNTIME_DIR.
  for pid in $(pgrep -f accessibility.conf); do
    if tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"; then
      /bin/kill -KILL "$pid" 2>/dev/null && stopped="$stopped $pid" &&
        echo "accessibility bus $pid killed after $kill_bus s" >>"$output_result.notas"
    fi
  done
  [ -n "$stopped" ] || { echo "error: the bus of this session could not be stopped" >&2; exit 1; }
  sleep 2
  {
    echo "--- at-spi processes right after"
    pgrep -a -f 'at-spi|accessibility.conf'
    # The session bus reactivates org.a11y.Bus (the launcher) on the first request.
    busctl --user call org.a11y.Bus /org/a11y/bus org.a11y.Bus GetAddress 2>&1
    sleep 3
    echo "--- at-spi processes after asking for the address"
    pgrep -a -f 'at-spi|accessibility.conf'
    # What remains on the new bus: connected names and applications the registry knows.
    echo "--- names on the new accessibility bus"
    busctl --address="unix:path=$XDG_RUNTIME_DIR/at-spi/bus" list --no-pager 2>&1
    echo "--- children of the desktop (applications) on the new bus"
    busctl --address="unix:path=$XDG_RUNTIME_DIR/at-spi/bus" call org.a11y.atspi.Registry \
      /org/a11y/atspi/accessible/root org.a11y.atspi.Accessible GetChildren 2>&1
  } >>"$output_result.notas"
fi

wait "$diagnostics"
current_status=$?
if [ "$witness" -eq 1 ]; then
  {
    echo "--- DeregisterEvent that the witness saw: $(grep -c 'member=DeregisterEvent' "$XDG_RUNTIME_DIR/monitor-desregistro.log")"
    grep -A2 'member=DeregisterEvent' "$XDG_RUNTIME_DIR/monitor-desregistro.log" | grep 'string' | sort | uniq -c | head -30
  } >>"$output_result.notas"
fi
[ -z "$frozen" ] || kill -CONT "$frozen" 2>/dev/null
for registration in gnome-shell gtk4 gtk3 extra-1 extra-2 extra-3; do
  if [ -s "$XDG_RUNTIME_DIR/$registration.log" ]; then
    echo "--- $registration.log (final)" >>"$output_result.notas"
    tail -8 "$XDG_RUNTIME_DIR/$registration.log" >>"$output_result.notas"
  fi
done
# The reader has to say that it lost the bus, and that it found the new one.
if [ -n "$kill_bus" ] && [ "$current_status" -eq 0 ]; then
  for mark in 'bus_perdidos?=[1-9]' 'bus_reconectados?=[1-9]'; do
    grep -Eq "$mark" "$output_result" || { echo "error: $mark is missing in the output" >&2; exit 1; }
  done
fi
exit "$current_status"
