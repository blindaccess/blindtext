#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
temporary=$(mktemp -d "${TMPDIR:-/tmp}/pruebas-audio-nulo.XXXXXXXX")
trap 'rm -rf "$temporary"' 0 HUP INT TERM
mkdir "$temporary/bin"

# Fail when a file has a text that must not be there, or when it cannot be read.
require_absent() { # PATTERN FILE
  found=0
  grep -qi "$1" "$2" || found=$?
  [ "$found" -eq 1 ] || { printf 'fallo: «%s» no tenía que estar en %s\n' "$1" "$2" >&2; exit 1; }
}

cat > "$temporary/bin/uname" <<'EOF'
#!/bin/sh
printf 'Linux\n'
EOF
cat > "$temporary/bin/setsid" <<'EOF'
#!/bin/sh
[ "${1:-}" = --wait ] && shift
exec "$@"
EOF
cat > "$temporary/bin/dbus-run-session" <<'EOF'
#!/bin/sh
[ "${1:-}" = -- ] && shift
export DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/audio-nulo-fixture
exec "$@"
EOF
cat > "$temporary/bin/pipewire" <<'EOF'
#!/bin/sh
printf 'pipewire\n' >> "$AUDIO_LOG"
EOF
cat > "$temporary/bin/pw-cli" <<'EOF'
#!/bin/sh
case "${1:-}" in
  info) exit 0 ;;
  create-node)
    [ "${2:-}" = adapter ] || exit 31
    case "${3:-}" in *factory.name=support.null-audio-sink*) ;; *) exit 32 ;; esac
    case "${3:-}" in *object.linger=true*) ;; *) exit 33 ;; esac
    : > "$AUDIO_CREATED"
    ;;
  *) exit 34 ;;
esac
EOF
cat > "$temporary/bin/pw-dump" <<'EOF'
#!/bin/sh
if [ -e "$AUDIO_CREATED" ]; then
  printf '[{"id":8675309,"type":"PipeWire:Interface:Node/3","info":{"props":{"node.name":"blindtext.audio.nulo","media.class":"Audio/Sink"}}}]\n'
else
  printf '[]\n'
fi
EOF
cat > "$temporary/bin/comando-prueba" <<'EOF'
#!/bin/sh
case "$XDG_RUNTIME_DIR" in */runtime) ;; *) exit 41 ;; esac
[ "$XDG_CONFIG_HOME" = "${XDG_RUNTIME_DIR%/runtime}/config" ] || exit 42
[ "$XDG_CACHE_HOME" = "${XDG_RUNTIME_DIR%/runtime}/cache" ] || exit 43
[ "$XDG_DATA_HOME" = "${XDG_RUNTIME_DIR%/runtime}/data" ] || exit 44
[ "$XDG_STATE_HOME" = "${XDG_RUNTIME_DIR%/runtime}/state" ] || exit 45
[ "$DBUS_SESSION_BUS_ADDRESS" = unix:path=/tmp/audio-nulo-fixture ] || exit 46
[ -e "$AUDIO_CREATED" ] || exit 47
[ "$1" = argumento ] || exit 48
# the sound card of the computer stays out, and the rest of the configuration is the usual one
grep -q 'hardware.audio = disabled' "${WIREPLUMBER_CONFIG_DIR%%:*}/wireplumber.conf.d/"*.conf || exit 49
case "$WIREPLUMBER_CONFIG_DIR" in *:/usr/share/wireplumber) ;; *) exit 50 ;; esac
printf '%s\n' "${XDG_RUNTIME_DIR%/runtime}" > "$AUDIO_ROOT_LOG"
exit "${AUDIO_EXIT:-0}"
EOF
chmod 700 "$temporary/bin/"*

PATH="$temporary/bin:$PATH" sh -n "$root/scripts/audio-null.sh" "$root/scripts/lib/session-isolated.sh"
PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" --ayuda > "$temporary/ayuda"
grep -q 'sumidero nulo' "$temporary/ayuda"
# regression: the interactive mode does not exist, neither in the help nor in the behavior.
require_absent 'interactiv' "$temporary/ayuda"
grep -q 'COMANDO' "$temporary/ayuda"
set +e
PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" > "$temporary/sin-comando" 2>&1 < /dev/null
current_status=$?
set -e
[ "$current_status" -eq 2 ] || { printf 'fallo: sin comando se esperaba salir con 2 y se obtuvo %s\n' "$current_status" >&2; exit 1; }
grep -q 'indique un comando' "$temporary/sin-comando"
require_absent 'listo: sumidero' "$temporary/sin-comando"

export AUDIO_LOG="$temporary/audio.log" AUDIO_CREATED="$temporary/created"
export AUDIO_ROOT_LOG="$temporary/root.log" HOME="$temporary/home"
mkdir "$HOME"
PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" -- comando-prueba argumento
directory=$(cat "$AUDIO_ROOT_LOG")
[ ! -e "$directory" ] || { printf 'fallo: quedó el directorio temporal %s\n' "$directory" >&2; exit 1; }
grep -q '^pipewire$' "$AUDIO_LOG"

set +e
AUDIO_EXIT=23 PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" -- comando-prueba argumento
current_status=$?
set -e
[ "$current_status" -eq 23 ] || { printf 'fallo: se esperaba propagar 23 y se obtuvo %s\n' "$current_status" >&2; exit 1; }
directory=$(cat "$AUDIO_ROOT_LOG")
[ ! -e "$directory" ] || { printf 'fallo: quedó el directorio temporal tras error del comando\n' >&2; exit 1; }

printf 'correcto: sintaxis, ayuda, comando obligatorio, sink validado por JSON, entorno XDG/D-Bus aislado, propagación de estado y limpieza\n'
