#!/bin/sh
# Linux regression for group signals in session-isolated.sh.

set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 2
helper=$root/scripts/lib/session-isolated.sh
setsid_real=$(command -v setsid)
for reader_command in setsid mktemp ps tr sleep cat dirname awk sed; do
  command -v "$reader_command" >/dev/null 2>&1 || {
    printf 'error: falta el comando requerido: %s\n' "$reader_command" >&2
    exit 2
  }
done
[ -x /bin/kill ] || {
  printf 'error: falta /bin/kill\n' >&2
  exit 2
}
[ "$(uname -s)" = Linux ] || {
  printf 'error: esta regresión se ejecuta en linux\n' >&2
  exit 2
}

base=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-prueba-grupo.XXXXXXXX") || exit 2
runner_pid=
canary_pid=
# The group of the case, kept until nothing of it is left.
own_group=
# A runner that ignores the request must not hold the end of the test. Its group is the one of the case.
end_runner() {
  /bin/kill -TERM "$runner_pid" 2>/dev/null || true
  waited=0
  while [ "$waited" -lt 30 ]; do
    case "$(ps -o stat= -p "$runner_pid" 2>/dev/null | tr -d ' ')" in '' | Z*) break ;; esac
    sleep 0.1
    waited=$((waited + 1))
  done
  runner_group=$(ps -o pgid= -p "$runner_pid" 2>/dev/null | tr -d ' ')
  if [ -n "$runner_group" ] && [ "$runner_group" != "$(ps -o pgid= -p $$ | tr -d ' ')" ]; then
    /bin/kill -KILL -- "-$runner_group" 2>/dev/null || true
  fi
  /bin/kill -KILL "$runner_pid" 2>/dev/null || true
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
    printf 'error: se aceptó un pgid inválido: <%s>\n' "$pgid_bad" >&2
    exit 1
  fi
  if session_pgid_signal TERM "$pgid_bad" 2>/dev/null; then
    printf 'error: se intentó señalar un pgid inválido: <%s>\n' "$pgid_bad" >&2
    exit 1
  fi
done
if session_pgid_signal STOP "$$" 2>/dev/null; then
  printf 'error: se aceptó una señal distinta de TERM o KILL\n' >&2
  exit 1
fi
pgid_current=$(ps -o pgid= -p "$$" | tr -d ' ')
if session_pgid_signal TERM "$pgid_current" 2>/dev/null; then
  printf 'error: el helper permitió señalar el grupo llamador\n' >&2
  exit 1
fi

mkdir "$base/bin"
cat > "$base/bin/setsid" <<'EOF'
#!/bin/sh
if [ "${TEST_EARLY_TERM:-0}" = 1 ]; then
  [ "$1" = --wait ] && shift
  [ "$1" = sh ] && [ "$2" = -c ] || exit 96
  shift 3
  exec "$TEST_REAL_SETSID" --wait sh -c 'printf "%s\n" "$$" > "$1" || exit 125; read -r grupo < "$1"; printf "%s\n%s\n" "$grupo" "${1%/grupo}" > "$TEST_EARLY_GROUP_LOG"; /bin/kill -TERM "$PPID"; shift; exec "$@"' "$@"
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
printf 'kill por path fue llamado: %s\n' "$*" >> "$TEST_KILL_LOG"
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
  [ -z "$present" ] || { printf 'quedó definida %s\n' "$variable" >&2; exit 1; }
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
session_error 'falta un programa'
EOF
chmod +x "$base/temprano" "$base/bin/setsid" "$base/bin/dbus-run-session" "$base/bin/kill" "$base/trabajador" "$base/runner" "$base/entorno"

sleep 60 &
canary_pid=$!
canary_pgid=$(ps -o pgid= -p "$canary_pid" | tr -d ' ')
[ "$canary_pgid" = "$pgid_current" ] || {
  printf 'error: el fixture no comparte grupo llamador con el canario\n' >&2
  exit 1
}

run_case() {
  operation_mode=$1
  use_case=$base/$operation_mode
  mkdir "$use_case"
  : > "$use_case/kill.log"
  test_early=0
  case "$operation_mode" in carrera*) test_early=1 ;; esac
  TEST_HELPER=$helper TEST_WORKER=$base/trabajador TEST_MODE=$operation_mode \
    TEST_WORKER_PID=$use_case/trabajador.pid TEST_KILL_LOG=$use_case/kill.log \
    TEST_REAL_SETSID=$setsid_real TEST_EARLY_TERM=$test_early TEST_EARLY_GROUP_LOG=$use_case/grupo-temprano \
    TMPDIR=$use_case PATH="$base/bin:/usr/bin:/bin" "$base/runner" \
    > "$use_case/salida.txt" 2>&1 &
  runner_pid=$!

  attempts=0
  group_file=
  if [ "$test_early" -eq 1 ]; then
    while [ ! -s "$use_case/grupo-temprano" ] && [ "$attempts" -lt 200 ]; do
      sleep 0.01
      attempts=$((attempts + 1))
    done
    [ -s "$use_case/grupo-temprano" ] || {
      printf 'error: no se disparó TERM en la carrera temprana de %s\n' "$operation_mode" >&2
      return 1
    }
    group_file=$use_case/grupo-temprano
    read -r object_group < "$group_file"
    own_group=$object_group
    directory_session=$(sed -n '2p' "$group_file")
  else
    while [ "$attempts" -lt 200 ]; do
      for candidate in "$use_case"/blindtext-sesion-prueba.*/grupo; do
        if [ -s "$candidate" ]; then group_file=$candidate; break; fi
      done
      [ -n "$group_file" ] && [ -s "$use_case/trabajador.pid" ] && break
      sleep 0.01
      attempts=$((attempts + 1))
    done
    [ -z "$group_file" ] || read -r own_group < "$group_file"
    [ -n "$group_file" ] && [ -s "$use_case/trabajador.pid" ] || {
      printf 'error: el grupo aislado no arrancó para %s\n' "$operation_mode" >&2
      return 1
    }
    object_group=$(cat "$group_file")
    directory_session=${group_file%/grupo}
  fi
  session_pgid_valid "$object_group" || {
    printf 'error: el grupo devuelto no es un pgid positivo: <%s>\n' "$object_group" >&2
    return 1
  }
  [ "$object_group" != "$pgid_current" ] || {
    printf 'error: el grupo aislado coincide con el grupo llamador\n' >&2
    return 1
  }
  # an early case has already had its TERM, and its runner may be gone by now
  [ "$test_early" -eq 1 ] || /bin/kill -TERM "$runner_pid" || return 1
  case "$operation_mode" in
    *reiterada)
      # during cleanup more signals arrive: they must be ignored and it must still finish.
      for event_signal in TERM INT HUP TERM; do
        sleep 0.2
        /bin/kill -"$event_signal" "$runner_pid" 2>/dev/null || true
      done
      ;;
  esac

  rounds=0
  completed_record=0
  while [ "$rounds" -lt 60 ]; do
    state_runner=$(ps -o stat= -p "$runner_pid" 2>/dev/null | tr -d ' ')
    case "$state_runner" in
      '' | Z*) completed_record=1; break ;;
    esac
    sleep 0.1
    rounds=$((rounds + 1))
  done
  [ "$completed_record" -eq 1 ] || {
    printf 'error: el runner quedó esperando después de TERM/KILL (%s)\n' "$operation_mode" >&2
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
    printf 'error: quedan procesos ejecutables en el grupo %s después de limpiar %s; procesos observados:\n' "$object_group" "$operation_mode" >&2
    ps -eo pid=,ppid=,pgid=,stat=,args= | awk -v grupo="$object_group" '$3 == grupo { print; encontrados = 1 } END { if (!encontrados) print "el grupo desapareció durante el diagnóstico" }' >&2
    return 1
  fi
  own_group=
  /bin/kill -0 "$canary_pid" 2>/dev/null || {
    printf 'error: la limpieza de %s señaló el grupo ajeno del fixture\n' "$operation_mode" >&2
    return 1
  }
  [ ! -s "$use_case/kill.log" ] || {
    printf 'error: se usó un kill encontrado por PATH\n' >&2
    return 1
  }
  [ ! -e "$directory_session" ] || {
    printf 'error: no se eliminó el runtime temporal de %s\n' "$operation_mode" >&2
    return 1
  }
  printf 'listo: grupo %s limpiado; el grupo llamador siguió vivo\n' "$operation_mode"
}

# the environment inherited from the user's session is not passed to the isolated group.
case_environment=$base/entorno-caso
mkdir "$case_environment"
if ! TEST_HELPER=$helper TMPDIR=$case_environment PATH="$base/bin:/usr/bin:/bin" \
  DBUS_SESSION_BUS_ADDRESS=x WAYLAND_DISPLAY=x WAYLAND_SOCKET=3 DISPLAY=:0 \
  PIPEWIRE_RUNTIME_DIR=/run/user/1000 PIPEWIRE_REMOTE=x SWAYSOCK=x NIRI_SOCKET=x \
  "$base/entorno"; then
  printf 'error: el aislamiento dejó variables de la sesión del usuario\n' >&2
  exit 1
fi
# The same check has to notice a helper that leaves one of them.
sed 's/ WAYLAND_SOCKET DISPLAY \\$/ WAYLAND_SOCKET \\/' "$helper" > "$base/incompleto.sh"
if left=$(TEST_HELPER=$base/incompleto.sh TMPDIR=$case_environment PATH="$base/bin:/usr/bin:/bin" \
  DISPLAY=:0 "$base/entorno" 2>&1) || [ "$left" != 'quedó definida DISPLAY' ]; then
  printf 'error: la prueba del entorno no nota una variable que quedó: %s\n' "$left" >&2
  exit 1
fi
printf 'listo: el entorno de la sesión del usuario no se hereda\n'

# A session that fails before it starts has nothing to stop, whatever its environment says.
: > "$base/kill-temprano.log"
sleep 60 &
stranger=$!
TEST_HELPER=$helper TEST_KILL_LOG=$base/kill-temprano.log TMPDIR=$case_environment \
  PATH="$base/bin:/usr/bin:/bin" group_session=$stranger process_session=$stranger \
  file_group=$base/grupo "$base/temprano" 2>/dev/null
early=$?
/bin/kill "$stranger"
wait "$stranger" 2>/dev/null
if [ "$early" -ne 2 ] || [ -s "$base/kill-temprano.log" ]; then
  printf 'error: una sesión que no arrancó señaló a un grupo ajeno\n' >&2
  exit 1
fi
printf 'listo: una sesión que no arranca no señala a nadie\n'

# Each dimension of a resolution has only digits.
for wrong in 12:3x720 800x7:20; do
  # shellcheck disable=SC1090 # the helper under test
  if (. "$helper" && session_validate_resolution "$wrong") 2>/dev/null; then
    printf 'error: se aceptó la resolución %s\n' "$wrong" >&2
    exit 1
  fi
done
printf 'listo: cada dimensión de la resolución se valida por separado\n'

run_case term || exit 1
run_case ignora-term || exit 1
run_case ignora-term-reiterada || exit 1
run_case carrera1 || exit 1
run_case carrera2 || exit 1
run_case carrera3 || exit 1
printf 'resultado: señales de grupo aisladas; TERM, escalada a KILL, señales repetidas durante la limpieza, tres carreras tempranas y entorno limpio verificados\n'
