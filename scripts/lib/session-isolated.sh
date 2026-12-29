# shellcheck shell=sh
# Functions shared by launchers of isolated Wayland compositors. Loaded with source; not run on its
# own.

session_error() {
  printf 'error: %s\n' "$1" >&2
  exit 2
}

# Refuse an output that is also one of these files under any name, because opening it empties it.
session_output_apart() { # OUTPUT FILE...
  output_apart=$1
  shift
  # this library is also read while the output is written
  set -- "$@" "${directory_script:?}/lib/session-isolated.sh"
  for file_apart in "$@"; do
    # a link may lead to a file that does not exist yet
    if [ "$output_apart" -ef "$file_apart" ] ||
      [ "$(readlink -f -- "$output_apart")" = "$(readlink -f -- "$file_apart")" ]; then
      session_error "--salida no puede apuntar a $file_apart"
    fi
  done
}

session_validate_resolution() {
  input_value=$1
  case "$input_value" in
    *x*) width=${input_value%x*}; high=${input_value#*x} ;;
    *) session_error "resolución inválida: use ANCHOxALTO, por ejemplo 1280x720" ;;
  esac
  for dimension in "$width" "$high"; do
    case "$dimension" in
      '' | *[!0-9]*) session_error "resolución inválida: use dos enteros positivos separados por x" ;;
    esac
  done
  case "$width" in *[1-9]*) ;; *) session_error "el ancho debe ser mayor que cero" ;; esac
  case "$high" in *[1-9]*) ;; *) session_error "el alto debe ser mayor que cero" ;; esac
  while [ "${width#0}" != "$width" ]; do width=${width#0}; done
  while [ "${high#0}" != "$high" ]; do high=${high#0}; done
  [ "${#width}" -le 10 ] && [ "${#high}" -le 10 ] || session_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  if [ "${#width}" -eq 10 ] && [ "$width" -gt 2147483647 ]; then
    session_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  fi
  if [ "${#high}" -eq 10 ] && [ "$high" -gt 2147483647 ]; then
    session_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  fi
}

# Only accepts a positive decimal pgid that fits in pid_t; the id is obtained from the leader
# written inside the new group, never from a process name.
session_pgid_valid() {
  pgid_validate=$1
  case "$pgid_validate" in
    '' | *[!0-9]*) return 1 ;;
    *[1-9]*) ;;
    *) return 1 ;;
  esac
  while [ "${pgid_validate#0}" != "$pgid_validate" ]; do pgid_validate=${pgid_validate#0}; done
  [ "${#pgid_validate}" -le 10 ] || return 1
  if [ "${#pgid_validate}" -eq 10 ] && [ "$pgid_validate" -gt 2147483647 ]; then
    return 1
  fi
  return 0
}

session_pgid_signal() {
  signal_pgid=$1
  pgid_signal=$2
  case "$signal_pgid" in TERM | KILL) ;; *) return 1 ;; esac
  session_pgid_valid "$pgid_signal" || return 1
  pgid_caller=$(ps -o pgid= -p "$$" 2>/dev/null | tr -d ' ') || return 1
  session_pgid_valid "$pgid_caller" || return 1
  [ "$pgid_signal" != "$pgid_caller" ] || return 1
  /bin/kill "-$signal_pgid" -- "-$pgid_signal"
}

session_pgid_exists() {
  session_pgid_valid "$1" || return 1
  /bin/kill -0 -- "-$1" 2>/dev/null || return 1
  # `kill -0` also counts zombies, which can no longer run work or receive useful signals. Waiting
  # for their reaping may be out of our control when the parent is init or an external subreaper.
  processes_group=$(ps -eo pgid=,stat=) || return 0
  if printf '%s\n' "$processes_group" | awk -v grupo="$1" '$1 == grupo && $2 !~ /^Z/ { activo = 1 } END { exit !activo }'; then
    return 0
  else
    state_inspection=$?
    [ "$state_inspection" -eq 1 ] && return 1
    return 0
  fi
}

session_isolated_recover_group() {
  [ -n "${directory:-}" ] && [ -n "${file_group:-}" ] || return 1
  [ "$file_group" = "$directory/grupo" ] || return 1
  rounds=0
  while [ ! -s "$file_group" ] && [ "$rounds" -lt 100 ]; do
    sleep 0.01
    rounds=$((rounds + 1))
  done
  [ -s "$file_group" ] || return 1
  group_recovered=$(cat "$file_group") || return 1
  session_pgid_valid "$group_recovered" || return 1
  group_session=$group_recovered
  return 0
}

session_isolated_clear() {
  current_status=$?
  # EXIT is removed so as not to enter again; signals are ignored while cleaning up, because
  # restoring them would let a second TERM, INT or HUP cut the cleanup halfway.
  trap - 0
  trap '' HUP INT TERM
  if ! session_pgid_valid "${group_session:-}"; then
    # If TERM arrives between startup and reading the marker, it recovers the pgid only from the
    # private file created for this child.
    session_isolated_recover_group || true
  fi
  if session_pgid_valid "${group_session:-}"; then
    session_pgid_signal TERM "$group_session" 2>/dev/null || true
    rounds=0
    while session_pgid_exists "$group_session" && [ "$rounds" -lt 20 ]; do
      sleep 0.1
      rounds=$((rounds + 1))
    done
    if session_pgid_exists "$group_session"; then
      # The group was created by this launcher and contains no user processes.
      session_pgid_signal KILL "$group_session" 2>/dev/null || true
    fi
    if [ -n "${process_session:-}" ]; then
      rounds=0
      while [ "$rounds" -lt 20 ]; do
        state_process=$(ps -o stat= -p "$process_session" 2>/dev/null | tr -d ' ')
        case "$state_process" in
          '' | Z*) wait "$process_session" 2>/dev/null || true; break ;;
        esac
        sleep 0.1
        rounds=$((rounds + 1))
      done
    fi
  fi
  rm -rf "$directory"
  exit "$current_status"
}

session_isolated_prepare() {
  object_name=$1
  [ "$(uname -s 2>/dev/null || true)" = Linux ] || session_error "esta sesión solo se puede ejecutar en linux"
  [ -x /bin/kill ] || session_error "falta /bin/kill para cerrar el grupo de procesos aislado"
  for reader_command in dbus-run-session setsid mktemp chmod mkdir rm ps tr sleep cat dirname ln awk; do
    command -v "$reader_command" >/dev/null 2>&1 || session_error "falta el comando requerido: $reader_command"
  done
  base=${TMPDIR:-/tmp}
  directory=$(mktemp -d "${base%/}/blindtext-sesion-${object_name}.XXXXXXXX") || session_error "no se pudo crear el directorio temporal en ${TMPDIR:-/tmp}"
  chmod 700 "$directory" || {
    rm -rf "$directory"
    session_error "no se pudieron proteger los permisos del directorio temporal"
  }
  # What the environment brings is of somebody else, and would be stopped.
  group_session=
  process_session=
  file_group=
  trap session_isolated_clear 0
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  mkdir "$directory/runtime" "$directory/config" "$directory/cache" "$directory/data" "$directory/state" || session_error "no se pudieron crear los directorios aislados"
  chmod 700 "$directory/runtime" || session_error "no se pudo proteger el directorio runtime"
  export XDG_RUNTIME_DIR="$directory/runtime"
  export XDG_CONFIG_HOME="$directory/config"
  export XDG_CACHE_HOME="$directory/cache"
  export XDG_DATA_HOME="$directory/data"
  export XDG_STATE_HOME="$directory/state"
  export XDG_SESSION_TYPE=wayland
  # Nothing from the user's session is inherited: neither the bus, nor the display or audio sockets.
  unset DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY \
    PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE SWAYSOCK NIRI_SOCKET
}

session_isolated_launch() {
  object_name=$1
  shift
  command -v "$1" >/dev/null 2>&1 || session_error "falta el compositor requerido: $1"
  file_group=$directory/grupo
  # setsid may fork if its caller is already a group leader; the process inside the new session logs
  # its pid and then is replaced by d-bus.
  setsid --wait sh -c 'printf "%s\n" "$$" > "$1" || exit 125; shift; exec "$@"' blindtext "$file_group" dbus-run-session -- "$@" &
  process_session=$!
  attempts=0
  while [ ! -s "$file_group" ] && kill -0 "$process_session" 2>/dev/null && [ "$attempts" -lt 100 ]; do
    sleep 0.01
    attempts=$((attempts + 1))
  done
  [ -s "$file_group" ] || session_error "no se pudo iniciar el grupo aislado de procesos"
  group_session=$(cat "$file_group")
  printf 'iniciando sesión aislada: %s\n' "$object_name"
  wait "$process_session"
}
