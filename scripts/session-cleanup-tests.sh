#!/bin/sh
# Linux regression for group signals in session-isolated.sh.

set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 2
helper=$root/scripts/lib/session-isolated.sh
setsid_real=$(command -v setsid)
for reader_command in setsid mktemp ps tr sleep cat dirname awk sed; do
  command -v "$reader_command" >/dev/null 2>&1 || {
    printf 'error: missing command: %s\n' "$reader_command" >&2
    exit 2
  }
done
[ -x /bin/kill ] || {
  printf 'error: /bin/kill is missing\n' >&2
  exit 2
}
[ "$(uname -s)" = Linux ] || {
  printf 'error: this test runs on Linux\n' >&2
  exit 2
}

base=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-test-group.XXXXXXXX") || exit 2
runner_pid=
canary_pid=
# The group of the case, kept until nothing of it is left.
own_group=
# Tell whether the runner goes on. Once it ends its number may be of a process that this test did not start.
runner_goes_on() {
  ps -o ppid= -o stat= -p "$runner_pid" 2>/dev/null |
    awk -v parent="$$" '$1 == parent && $2 !~ /^Z/ { found = 1 } END { exit !found }'
}
signal_runner() { # SIGNAL
  ! runner_goes_on || /bin/kill -"$1" "$runner_pid" 2>/dev/null || true
}
# A runner that ignores the request must not hold the end of the test. Its group is the one of this test, so
# only the runner is stopped here, and the group of the case apart.
end_runner() {
  signal_runner TERM
  waited=0
  while [ "$waited" -lt 30 ] && runner_goes_on; do
    sleep 0.1
    waited=$((waited + 1))
  done
  signal_runner KILL
  wait "$runner_pid" 2>/dev/null || true
}
# The group of the case is stopped also when its runner has already ended.
end_group() {
  session_pgid_signal KILL "$own_group" 2>/dev/null || true
  waited=0
  while session_pgid_exists "$own_group" && [ "$waited" -lt 30 ]; do
    sleep 0.1
    waited=$((waited + 1))
  done
}
clear_test() {
  [ -z "$runner_pid" ] || end_runner
  [ -z "$own_group" ] || end_group
  [ -z "$canary_pid" ] || /bin/kill -TERM "$canary_pid" 2>/dev/null || true
  [ -z "$canary_pid" ] || wait "$canary_pid" 2>/dev/null || true
  /bin/rm -rf "$base"
}
trap clear_test 0

# shellcheck source=lib/session-isolated.sh
. "$helper"
for pgid_bad in '' 0 -1 1x 2147483648 99999999999999999999; do
  if session_pgid_valid "$pgid_bad"; then
    printf 'error: an invalid pgid was accepted: <%s>\n' "$pgid_bad" >&2
    exit 1
  fi
  if session_pgid_signal TERM "$pgid_bad" 2>/dev/null; then
    printf 'error: a signal was going to an invalid pgid: <%s>\n' "$pgid_bad" >&2
    exit 1
  fi
done
if session_pgid_signal STOP "$$" 2>/dev/null; then
  printf 'error: a signal other than TERM or KILL was accepted\n' >&2
  exit 1
fi
pgid_current=$(ps -o pgid= -p "$$" | tr -d ' ')
if session_pgid_signal TERM "$pgid_current" 2>/dev/null; then
  printf 'error: the helper let a signal go to the group of the caller\n' >&2
  exit 1
fi

mkdir "$base/bin"
cat > "$base/bin/setsid" <<'EOF'
#!/bin/sh
if [ "${TEST_EARLY_TERM:-0}" = 1 ]; then
  [ "$1" = --wait ] && shift
  [ "$1" = sh ] && [ "$2" = -c ] || exit 96
  shift 3
  exec "$TEST_REAL_SETSID" --wait sh -c 'printf "%s\n" "$$" > "$1" || exit 125; read -r group < "$1"; printf "%s\n%s\n" "$group" "${1%/group}" > "$TEST_EARLY_GROUP_LOG"; /bin/kill -TERM "$PPID"; shift; exec "$@"' "$@"
fi
exec "$TEST_REAL_SETSID" "$@"
EOF
cat > "$base/bin/dbus-run-session" <<'EOF'
#!/bin/sh
[ "$1" = -- ] && shift
exec "$@"
EOF
cat > "$base/bin/kill" <<'EOF'
#!/bin/sh
printf 'the kill of the path was called: %s\n' "$*" >> "$TEST_KILL_LOG"
exit 97
EOF
cat > "$base/trabajador" <<'EOF'
#!/bin/sh
# the pid is published once the case is ready for the signal that the test sends
case "$1" in
  ignora-term*)
    trap '' TERM
    printf '%s\n' "$$" > "$TEST_WORKER_PID"
    while :; do sleep 1; done
    ;;
  *)
    printf '%s\n' "$$" > "$TEST_WORKER_PID"
    exec sleep 60
    ;;
esac
EOF
cat > "$base/entorno" <<'EOF'
#!/bin/sh
set -u
. "$TEST_HELPER"
session_isolated_prepare entorno
for variable in DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY \
  PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE SWAYSOCK NIRI_SOCKET; do
  eval "present=\${$variable+puesta}"
  [ -z "$present" ] || { printf 'still defined: %s\n' "$variable" >&2; exit 1; }
done
EOF
cat > "$base/runner" <<'EOF'
#!/bin/sh
set -u
. "$TEST_HELPER"
session_isolated_prepare prueba
session_isolated_launch prueba "$TEST_WORKER" "$TEST_MODE"
EOF
cat > "$base/temprano" <<'EOF'
#!/bin/sh
set -u
. "$TEST_HELPER"
session_pgid_signal() { printf '%s\n' "$*" >> "$TEST_KILL_LOG"; }
session_isolated_prepare temprano
session_error 'a program is missing'
EOF
chmod +x "$base/temprano" "$base/bin/setsid" "$base/bin/dbus-run-session" "$base/bin/kill" "$base/trabajador" "$base/runner" "$base/entorno"

sleep 60 &
canary_pid=$!
canary_pgid=$(ps -o pgid= -p "$canary_pid" | tr -d ' ')
[ "$canary_pgid" = "$pgid_current" ] || {
  printf 'error: the fixture does not share the group of the caller with the canary\n' >&2
  exit 1
}

run_case() {
  operation_mode=$1
  use_case=$base/$operation_mode
  mkdir "$use_case"
  : > "$use_case/kill.log"
  test_early=0
  case "$operation_mode" in race*) test_early=1 ;; esac
  TEST_HELPER=$helper TEST_WORKER=$base/trabajador TEST_MODE=$operation_mode \
    TEST_WORKER_PID=$use_case/trabajador.pid TEST_KILL_LOG=$use_case/kill.log \
    TEST_REAL_SETSID=$setsid_real TEST_EARLY_TERM=$test_early TEST_EARLY_GROUP_LOG=$use_case/early-group \
    TMPDIR=$use_case PATH="$base/bin:/usr/bin:/bin" "$base/runner" \
    > "$use_case/salida.txt" 2>&1 &
  runner_pid=$!

  attempts=0
  group_file=
  if [ "$test_early" -eq 1 ]; then
    while [ ! -s "$use_case/early-group" ] && [ "$attempts" -lt 200 ]; do
      sleep 0.01
      attempts=$((attempts + 1))
    done
    [ -s "$use_case/early-group" ] || {
      printf 'error: TERM did not go off in the early race of %s\n' "$operation_mode" >&2
      return 1
    }
    group_file=$use_case/early-group
    read -r object_group < "$group_file"
    own_group=$object_group
    directory_session=$(sed -n '2p' "$group_file")
  else
    while [ "$attempts" -lt 200 ]; do
      for candidate in "$use_case"/blindtext-sesion-prueba.*/group; do
        if [ -s "$candidate" ]; then group_file=$candidate; break; fi
      done
      [ -n "$group_file" ] && [ -s "$use_case/trabajador.pid" ] && break
      sleep 0.01
      attempts=$((attempts + 1))
    done
    [ -z "$group_file" ] || read -r own_group < "$group_file"
    [ -n "$group_file" ] && [ -s "$use_case/trabajador.pid" ] || {
      printf 'error: the isolated group did not start for %s\n' "$operation_mode" >&2
      return 1
    }
    object_group=$(cat "$group_file")
    directory_session=${group_file%/group}
  fi
  session_pgid_valid "$object_group" || {
    printf 'error: the group that came back is not a positive pgid: <%s>\n' "$object_group" >&2
    return 1
  }
  [ "$object_group" != "$pgid_current" ] || {
    printf 'error: the isolated group is that of the caller\n' >&2
    return 1
  }
  # an early case has already had its TERM, and its runner may be gone by now
  [ "$test_early" -eq 1 ] || /bin/kill -TERM "$runner_pid" || return 1
  case "$operation_mode" in
    *reiterada)
      # during cleanup more signals arrive: they must be ignored and it must still finish.
      for event_signal in TERM INT HUP TERM; do
        sleep 0.2
        signal_runner "$event_signal"
      done
      ;;
  esac

  rounds=0
  completed_record=0
  while [ "$rounds" -lt 60 ]; do
    runner_goes_on || { completed_record=1; break; }
    sleep 0.1
    rounds=$((rounds + 1))
  done
  [ "$completed_record" -eq 1 ] || {
    printf 'error: the runner was left waiting after TERM/KILL (%s)\n' "$operation_mode" >&2
    return 1
  }
  wait "$runner_pid" 2>/dev/null || true
  runner_pid=

  rounds=0
  while session_pgid_exists "$object_group" && [ "$rounds" -lt 50 ]; do
    sleep 0.1
    rounds=$((rounds + 1))
  done
  if session_pgid_exists "$object_group"; then
    printf 'error: group %s still has processes after cleaning %s; these were seen:\n' "$object_group" "$operation_mode" >&2
    ps -eo pid=,ppid=,pgid=,stat=,args= | awk -v group="$object_group" '$3 == group { print; found = 1 } END { if (!found) print "the group went away during the diagnostic" }' >&2
    return 1
  fi
  own_group=
  /bin/kill -0 "$canary_pid" 2>/dev/null || {
    printf 'error: the cleanup of %s sent a signal to the other group of the fixture\n' "$operation_mode" >&2
    return 1
  }
  [ ! -s "$use_case/kill.log" ] || {
    printf 'error: a kill found through PATH was used\n' >&2
    return 1
  }
  [ ! -e "$directory_session" ] || {
    printf 'error: the temporary runtime of %s was not deleted\n' "$operation_mode" >&2
    return 1
  }
  printf 'passed: group %s was cleaned and the group of the caller is still alive\n' "$operation_mode"
}

# the environment inherited from the user's session is not passed to the isolated group.
case_environment=$base/entorno-caso
mkdir "$case_environment"
if ! TEST_HELPER=$helper TMPDIR=$case_environment PATH="$base/bin:/usr/bin:/bin" \
  DBUS_SESSION_BUS_ADDRESS=x WAYLAND_DISPLAY=x WAYLAND_SOCKET=3 DISPLAY=:0 \
  PIPEWIRE_RUNTIME_DIR=/run/user/1000 PIPEWIRE_REMOTE=x SWAYSOCK=x NIRI_SOCKET=x \
  "$base/entorno"; then
  printf 'error: the isolation left variables of the session of the user\n' >&2
  exit 1
fi
# The same check has to notice a helper that leaves one of them.
sed 's/ WAYLAND_SOCKET DISPLAY \\$/ WAYLAND_SOCKET \\/' "$helper" > "$base/incompleto.sh"
if left=$(TEST_HELPER=$base/incompleto.sh TMPDIR=$case_environment PATH="$base/bin:/usr/bin:/bin" \
  DISPLAY=:0 "$base/entorno" 2>&1) || [ "$left" != 'still defined: DISPLAY' ]; then
  printf 'error: the test of the environment does not notice a variable that was left: %s\n' "$left" >&2
  exit 1
fi
printf 'passed: the environment of the session of the user is not inherited\n'

# A session that fails before it starts has nothing to stop, whatever its environment says.
: > "$base/kill-temprano.log"
sleep 60 &
stranger=$!
TEST_HELPER=$helper TEST_KILL_LOG=$base/kill-temprano.log TMPDIR=$case_environment \
  PATH="$base/bin:/usr/bin:/bin" group_session=$stranger process_session=$stranger \
  file_group=$base/group "$base/temprano" 2>/dev/null
early=$?
/bin/kill "$stranger"
wait "$stranger" 2>/dev/null
if [ "$early" -ne 2 ] || [ -s "$base/kill-temprano.log" ]; then
  printf 'error: a session that did not start sent a signal to another group\n' >&2
  exit 1
fi
printf 'passed: a session that does not start sends no signal to anybody\n'

# Each dimension of a resolution has only digits. What is wrong is refused for that and for nothing else.
for resolution in 1280x720 12:3x720 800x7:20; do
  # shellcheck disable=SC1090 # the helper under test
  said=$( (. "$helper" && session_validate_resolution "$resolution") 2>&1)
  answer="$? $said"
  case "$resolution" in
    *:*) expected='2 error: invalid resolution: use two positive integers separated by x' ;;
    *) expected='0 ' ;;
  esac
  if [ "$answer" != "$expected" ]; then
    printf 'error: resolution %s gave: %s\n' "$resolution" "$answer" >&2
    exit 1
  fi
done
printf 'passed: each dimension of the resolution is checked apart\n'

run_case term || exit 1
run_case ignora-term || exit 1
run_case ignora-term-reiterada || exit 1
run_case race1 || exit 1
run_case race2 || exit 1
run_case race3 || exit 1
printf 'result: checked isolated group signals, TERM and then KILL, repeated signals during the cleanup, three early races and a clean environment\n'
