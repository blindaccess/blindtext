# shellcheck shell=sh
# Processes of the private session where a measurement runs. It is loaded with a dot.

# Stop the programs with this name that belong to the session of the caller, and no other. The ones
# of a session have its runtime folder in their environment.
stop_in_session() { # NAME
  for session_process in $(pgrep -u "$(id -u)" -x "$1"); do
    if tr '\0' '\n' <"/proc/$session_process/environ" 2>/dev/null |
      grep -qxF "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"; then
      kill -TERM "$session_process" 2>/dev/null
    fi
  done
}

# Ask a process of the caller to end, and end it if it does not in this many tenths of a second.
# The status is the one of the process.
end_child() { # PID TENTHS
  kill -TERM "$1" 2>/dev/null
  child_naps=$2
  while [ "$child_naps" -gt 0 ] && kill -0 "$1" 2>/dev/null; do
    sleep 0.1
    child_naps=$((child_naps - 1))
  done
  ! kill -0 "$1" 2>/dev/null || kill -KILL "$1" 2>/dev/null
  wait "$1" 2>/dev/null
}

# The same, and tell when it had to be forced. `child_status` keeps the status of the process.
close_child() { # PID TENTHS NAME
  end_child "$1" "$2"
  child_status=$?
  [ "$child_status" -ne 137 ] || { echo "error: $3 did not end when it was asked to" >&2; return 1; }
}

# Wait for a process that ends by itself, and force it if it does not in this many tenths of a second.
wait_child() { # PID TENTHS NAME
  child_naps=$2
  while [ "$child_naps" -gt 0 ] && kill -0 "$1" 2>/dev/null; do
    sleep 0.1
    child_naps=$((child_naps - 1))
  done
  ! kill -0 "$1" 2>/dev/null || { echo "error: $3 did not end in time" >&2; kill -KILL "$1" 2>/dev/null; }
  wait "$1" 2>/dev/null
}

# Ask the recorder to end. One that had ended before, or that fails, leaves a recording that nobody can trust.
close_recorder() { # PID ERRORS
  close_child "$1" 100 "the recorder" || return 1
  [ "$child_status" -eq 0 ] || {
    echo "error: the recorder ended with $child_status, and the audio may be cut" >&2
    cat "$2" >&2
    return 1
  }
}
