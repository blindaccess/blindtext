# Functions shared by launchers of isolated Wayland compositors. Loaded with source; not run on its
# own.

sesion_error() {
  printf 'error: %s\n' "$1" >&2
  exit 2
}

sesion_validar_resolucion() {
  valor=$1
  case "$valor" in
    *x*) ancho=${valor%x*}; alto=${valor#*x} ;;
    *) sesion_error "resolución inválida: use ANCHOxALTO, por ejemplo 1280x720" ;;
  esac
  case "$ancho:$alto" in
    *[!0-9:]* | :* | *:) sesion_error "resolución inválida: use dos enteros positivos separados por x" ;;
  esac
  case "$ancho" in *[1-9]*) ;; *) sesion_error "el ancho debe ser mayor que cero" ;; esac
  case "$alto" in *[1-9]*) ;; *) sesion_error "el alto debe ser mayor que cero" ;; esac
  while [ "${ancho#0}" != "$ancho" ]; do ancho=${ancho#0}; done
  while [ "${alto#0}" != "$alto" ]; do alto=${alto#0}; done
  [ "${#ancho}" -le 10 ] && [ "${#alto}" -le 10 ] || sesion_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  if [ "${#ancho}" -eq 10 ] && [ "$ancho" -gt 2147483647 ]; then
    sesion_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  fi
  if [ "${#alto}" -eq 10 ] && [ "$alto" -gt 2147483647 ]; then
    sesion_error "resolución fuera de rango: cada dimensión debe ser como máximo 2147483647"
  fi
}

# Only accepts a positive decimal pgid that fits in pid_t; the id is obtained from the leader
# written inside the new group, never from a process name.
sesion_pgid_valido() {
  pgid_validar=$1
  case "$pgid_validar" in
    '' | *[!0-9]*) return 1 ;;
    *[1-9]*) ;;
    *) return 1 ;;
  esac
  while [ "${pgid_validar#0}" != "$pgid_validar" ]; do pgid_validar=${pgid_validar#0}; done
  [ "${#pgid_validar}" -le 10 ] || return 1
  if [ "${#pgid_validar}" -eq 10 ] && [ "$pgid_validar" -gt 2147483647 ]; then
    return 1
  fi
  return 0
}

sesion_pgid_senialar() {
  senal_pgid=$1
  pgid_senialar=$2
  case "$senal_pgid" in TERM | KILL) ;; *) return 1 ;; esac
  sesion_pgid_valido "$pgid_senialar" || return 1
  pgid_llamador=$(ps -o pgid= -p "$$" 2>/dev/null | tr -d ' ') || return 1
  sesion_pgid_valido "$pgid_llamador" || return 1
  [ "$pgid_senialar" != "$pgid_llamador" ] || return 1
  /bin/kill "-$senal_pgid" -- "-$pgid_senialar"
}

sesion_pgid_existe() {
  sesion_pgid_valido "$1" || return 1
  /bin/kill -0 -- "-$1" 2>/dev/null || return 1
  # `kill -0` also counts zombies, which can no longer run work or receive useful signals. Waiting
  # for their reaping may be out of our control when the parent is init or an external subreaper.
  procesos_grupo=$(ps -eo pgid=,stat=) || return 0
  if printf '%s\n' "$procesos_grupo" | awk -v grupo="$1" '$1 == grupo && $2 !~ /^Z/ { activo = 1 } END { exit !activo }'; then
    return 0
  else
    estado_inspeccion=$?
    [ "$estado_inspeccion" -eq 1 ] && return 1
    return 0
  fi
}

sesion_aislada_recuperar_grupo() {
  [ -n "${directorio:-}" ] && [ -n "${archivo_grupo:-}" ] || return 1
  [ "$archivo_grupo" = "$directorio/grupo" ] || return 1
  vueltas=0
  while [ ! -s "$archivo_grupo" ] && [ "$vueltas" -lt 100 ]; do
    sleep 0.01
    vueltas=$((vueltas + 1))
  done
  [ -s "$archivo_grupo" ] || return 1
  grupo_recuperado=$(cat "$archivo_grupo") || return 1
  sesion_pgid_valido "$grupo_recuperado" || return 1
  grupo_sesion=$grupo_recuperado
  return 0
}

sesion_aislada_limpiar() {
  estado=$?
  # EXIT is removed so as not to enter again; signals are ignored while cleaning up, because
  # restoring them would let a second TERM, INT or HUP cut the cleanup halfway.
  trap - 0
  trap '' HUP INT TERM
  if ! sesion_pgid_valido "${grupo_sesion:-}"; then
    # If TERM arrives between startup and reading the marker, it recovers the pgid only from the
    # private file created for this child.
    sesion_aislada_recuperar_grupo || true
  fi
  if sesion_pgid_valido "${grupo_sesion:-}"; then
    sesion_pgid_senialar TERM "$grupo_sesion" 2>/dev/null || true
    vueltas=0
    while sesion_pgid_existe "$grupo_sesion" && [ "$vueltas" -lt 20 ]; do
      sleep 0.1
      vueltas=$((vueltas + 1))
    done
    if sesion_pgid_existe "$grupo_sesion"; then
      # The group was created by this launcher and contains no user processes.
      sesion_pgid_senialar KILL "$grupo_sesion" 2>/dev/null || true
    fi
    if [ -n "${proceso_sesion:-}" ]; then
      vueltas=0
      while [ "$vueltas" -lt 20 ]; do
        estado_proceso=$(ps -o stat= -p "$proceso_sesion" 2>/dev/null | tr -d ' ')
        case "$estado_proceso" in
          '' | Z*) wait "$proceso_sesion" 2>/dev/null || true; break ;;
        esac
        sleep 0.1
        vueltas=$((vueltas + 1))
      done
    fi
  fi
  rm -rf "$directorio"
  exit "$estado"
}

sesion_aislada_preparar() {
  nombre=$1
  [ "$(uname -s 2>/dev/null || true)" = Linux ] || sesion_error "esta sesión solo se puede ejecutar en linux"
  [ -x /bin/kill ] || sesion_error "falta /bin/kill para cerrar el grupo de procesos aislado"
  for comando in dbus-run-session setsid mktemp chmod mkdir rm ps tr sleep cat dirname ln awk; do
    command -v "$comando" >/dev/null 2>&1 || sesion_error "falta el comando requerido: $comando"
  done
  base=${TMPDIR:-/tmp}
  directorio=$(mktemp -d "${base%/}/blindtext-sesion-${nombre}.XXXXXXXX") || sesion_error "no se pudo crear el directorio temporal en ${TMPDIR:-/tmp}"
  chmod 700 "$directorio" || {
    rm -rf "$directorio"
    sesion_error "no se pudieron proteger los permisos del directorio temporal"
  }
  trap sesion_aislada_limpiar 0
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  mkdir "$directorio/runtime" "$directorio/config" "$directorio/cache" "$directorio/data" "$directorio/state" || sesion_error "no se pudieron crear los directorios aislados"
  chmod 700 "$directorio/runtime" || sesion_error "no se pudo proteger el directorio runtime"
  export XDG_RUNTIME_DIR="$directorio/runtime"
  export XDG_CONFIG_HOME="$directorio/config"
  export XDG_CACHE_HOME="$directorio/cache"
  export XDG_DATA_HOME="$directorio/data"
  export XDG_STATE_HOME="$directorio/state"
  export XDG_SESSION_TYPE=wayland
  # Nothing from the user's session is inherited: neither the bus, nor the display or audio sockets.
  unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY \
    PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE SWAYSOCK NIRI_SOCKET
}

sesion_aislada_lanzar() {
  nombre=$1
  shift
  command -v "$1" >/dev/null 2>&1 || sesion_error "falta el compositor requerido: $1"
  archivo_grupo=$directorio/grupo
  # setsid may fork if its caller is already a group leader; the process inside the new session logs
  # its pid and then is replaced by d-bus.
  setsid --wait sh -c 'printf "%s\n" "$$" > "$1" || exit 125; shift; exec "$@"' blindtext "$archivo_grupo" dbus-run-session -- "$@" &
  proceso_sesion=$!
  intentos=0
  while [ ! -s "$archivo_grupo" ] && kill -0 "$proceso_sesion" 2>/dev/null && [ "$intentos" -lt 100 ]; do
    sleep 0.01
    intentos=$((intentos + 1))
  done
  [ -s "$archivo_grupo" ] || sesion_error "no se pudo iniciar el grupo aislado de procesos"
  grupo_sesion=$(cat "$archivo_grupo")
  printf 'iniciando sesión aislada: %s\n' "$nombre"
  wait "$proceso_sesion"
}
