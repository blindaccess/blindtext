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
# Seconds that a reader has to end by itself, and those of the process that waits for it.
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
  naps=$(($2 * 20))
  while [ "$naps" -gt 0 ] && kill -0 "$1" 2>/dev/null; do
    sleep 0.05
    naps=$((naps - 1))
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

# Find the greeter that SDDM runs in this account.
find_sddm_greeter() {
  pgrep -o -u "$(id -u)" -f '^/usr/bin/sddm-greeter' || true
}

# Start before the first SDDM greeter so its initial focus is announced.
if [ "${1:-}" = --watch-sddm ]; then
  while :; do
    start_reader
    until watched_pid=$(find_sddm_greeter) && [ -n "$watched_pid" ]; do
      sleep 0.2
    done
    follow_greeter "$watched_pid"
    stop_reader
    until [ -n "$(find_sddm_greeter)" ]; do
      sleep 0.5
    done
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
