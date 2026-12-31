#!/bin/sh
# Keep the conditional GNOME entry alive and recover speech if startup fails.
set -u
# A process that this script did not start is never its own.
waiter_pid=

# Stop the reader when GNOME disables the accessibility setting or ends the session.
stop_reader() {
  is_ending=1
  # the start that has just been asked for is told once its number is known
  [ "$is_launching" -eq 0 ] || return 0
  trap '' HUP INT TERM
  if [ -n "$waiter_pid" ]; then
    kill "$waiter_pid" 2>/dev/null || true
    wait "$waiter_pid" 2>/dev/null || true
  fi
  systemctl --user stop blindtext.service >/dev/null 2>&1 || true
  exit 0
}
is_ending=0
is_launching=1
trap stop_reader HUP INT TERM

# Attach to a single start job until the reader exits or fails.
systemctl --user start --wait blindtext.service &
waiter_pid=$!
is_launching=0
[ "$is_ending" -eq 0 ] || stop_reader
if wait "$waiter_pid"; then
  exit 0
fi
waiter_pid=

# Stop any restart loop before handing accessibility back to Orca.
if ! systemctl --user stop blindtext.service >/dev/null 2>&1 &&
  systemctl --user is-active --quiet blindtext.service; then
  exit 0
fi
exec orca --replace
