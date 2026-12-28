#!/bin/sh
# Run inside the GDM session bus and recover with its original reader.
set -u

# A process that this script did not start is never its own.
reader_pid=
# Seconds that the reader has to end by itself.
READER_GRACE=3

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

# Forward the greeter's stop request to the active reader, and end one that hangs.
stop_reader() {
  is_ending=1
  # the reader that has just been started is told once its number is known
  [ "$is_launching" -eq 0 ] || return 0
  trap '' HUP INT TERM
  [ -z "$reader_pid" ] || end_process "$reader_pid" "$READER_GRACE"
  exit 0
}
is_ending=0
is_launching=1
trap stop_reader HUP INT TERM

# Keep one direct reader until the session disables it or it fails.
directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 1
"$directory/blindtext" --compatibilidad orca &
reader_pid=$!
is_launching=0
[ "$is_ending" -eq 0 ] || stop_reader
if wait "$reader_pid"; then
  exit 0
fi
reader_pid=

# Restore the native GDM reader after an unsuccessful exit.
exec /usr/bin/orca --disable main-window,splash-window --enable speech,braille
