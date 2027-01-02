#!/bin/sh
# Speak on a LightDM, greetd or SDDM login screen for as long as its greeter runs.
#
# Usage: login-reader.sh COMMAND [ARGUMENT...]   run a greeter with speech
#        login-reader.sh --watch-sddm            follow each SDDM greeter
set -u
directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 1
reader_pid=
greeter_pid=
child_pid=
# Seconds that a reader or a greeter has to end by itself, and those of the process that waits for it.
READER_GRACE=3
WRAPPER_GRACE=5

# The reader does not ask for the keys of a desktop on a login screen.
export XDG_SESSION_CLASS=greeter

# Use the greeter account's own bus, where its audio server also runs.
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && [ -S "${XDG_RUNTIME_DIR:-/nonexistent}/bus" ]; then
  export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
fi

# Ask a process of ours to end, and end it if it does not in this many seconds. Each nap also collects
# what has ended, so nothing is left behind that could end another process later.
end_process() {
  kill -TERM "$1" 2>/dev/null || true
  naps=0
  while [ "$naps" -lt $(($2 * 20)) ] && kill -0 "$1" 2>/dev/null; do
    sleep 0.05
    naps=$((naps + 1))
    # a shell that had just begun may have missed the first request, and its reader would be left alone
    [ "$naps" -ne 10 ] || kill -TERM "$1" 2>/dev/null || true
  done
  ! kill -0 "$1" 2>/dev/null || kill -KILL "$1" 2>/dev/null || true
  wait "$1" 2>/dev/null || true
}

# Keep one reader and recover with Orca when it fails.
run_reader() {
  trap end_child HUP INT TERM
  "$directory/blindtext" --compatibilidad orca &
  child_pid=$!
  [ "$is_ending" -eq 0 ] || end_child
  wait "$child_pid" && exit 0
  child_pid=
  [ "$is_ending" -eq 0 ] || exit 0
  /usr/bin/orca --enable speech &
  child_pid=$!
  [ "$is_ending" -eq 0 ] || end_child
  wait "$child_pid"
}

# End the reader that runs. A request that comes while one starts waits until it can be told.
is_ending=0
end_child() {
  is_ending=1
  [ -n "$child_pid" ] || return 0
  end_process "$child_pid" "$READER_GRACE"
  exit 0
}

# Release the keyboard and the sound card before the user session starts.
stop_reader() {
  if [ -n "$reader_pid" ]; then
    end_process "$reader_pid" "$WRAPPER_GRACE"
    reader_pid=
  fi
}

# Forward the login manager's stop request to both processes.
# shellcheck disable=SC2329 # the trap calls it
stop_all() {
  # what has just been started has no number yet, and it would be left alone
  if [ "$is_launching" -eq 1 ]; then
    is_stopping=1
    return 0
  fi
  trap '' HUP INT TERM
  if [ -n "$greeter_pid" ]; then
    kill -TERM "$greeter_pid" 2>/dev/null || true
  fi
  stop_reader
  # one that does not listen would stay on the screen with nobody to follow it
  [ -z "$greeter_pid" ] || end_process "$greeter_pid" "$READER_GRACE"
  exit 0
}
is_launching=0
is_stopping=0
trap stop_all HUP INT TERM

# Attend the request that came during a start.
end_launch() {
  is_launching=0
  [ "$is_stopping" -eq 0 ] || stop_all
}

start_reader() {
  is_launching=1
  run_reader &
  reader_pid=$!
  end_launch
}

# Follow a greeter to its end with a reader that speaks. One that ended well is not wanted any more,
# and when both readers fail they start again, each time a bit later.
follow_greeter() { # PID
  naps_before_retry=-1
  pause=5
  while kill -0 "$1" 2>/dev/null; do
    if [ -n "$reader_pid" ] && ! kill -0 "$reader_pid" 2>/dev/null; then
      ended_pid=$reader_pid
      reader_pid=
      if ! wait "$ended_pid"; then
        naps_before_retry=$pause
        [ "$pause" -ge 100 ] || pause=$((pause * 2))
      fi
    elif [ "$naps_before_retry" -eq 0 ]; then
      start_reader
    fi
    [ "$naps_before_retry" -lt 0 ] || naps_before_retry=$((naps_before_retry - 1))
    sleep 0.2
  done
}

# Find the greeter that SDDM runs in this account, if there is one. It fails if nobody can know.
find_sddm_greeter() {
  watched_pid=$(pgrep -o -u "$(id -u)" -f '^/usr/bin/sddm-greeter')
  case $? in 0 | 1) return 0 ;; *) return 1 ;; esac
}

# Naps of a fifth of a second that a reader speaks without a greeter, and that a search can fail.
EARLY_NAPS=150
FAILED_NAPS=50

# Wait for the next greeter. A reader that nobody follows must not go on into the session of a user.
wait_for_sddm_greeter() {
  naps_waited=0
  naps_failed=0
  while :; do
    if find_sddm_greeter; then
      naps_failed=0
      [ -z "$watched_pid" ] || return 0
    else
      naps_failed=$((naps_failed + 1))
    fi
    if [ "$naps_failed" -ge "$FAILED_NAPS" ]; then
      echo "blindtext-login: no puedo saber si SDDM muestra su pantalla" >&2
      stop_reader
      exit 1
    fi
    naps_waited=$((naps_waited + 1))
    [ "$naps_waited" -ne "$EARLY_NAPS" ] || stop_reader
    sleep 0.2
  done
}

# Start before the first SDDM greeter so its initial focus is announced.
if [ "${1:-}" = --watch-sddm ]; then
  start_reader
  while :; do
    wait_for_sddm_greeter
    [ -n "$reader_pid" ] || start_reader
    follow_greeter "$watched_pid"
    stop_reader
  done
fi

# Run the greetd greeter and return its result to the login manager.
[ "$#" -gt 0 ] || exit 2
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
start_reader
# The shell takes the input away from what it runs in the background, and some greeters read there.
exec 3<&0
is_launching=1
"$@" <&3 3<&- &
greeter_pid=$!
exec 3<&-
end_launch
follow_greeter "$greeter_pid"
wait "$greeter_pid"
status=$?
greeter_pid=
stop_reader
exit "$status"
