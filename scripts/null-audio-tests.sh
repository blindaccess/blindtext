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
  [ "$found" -eq 1 ] || { printf 'failure: «%s» should not be in %s\n' "$1" "$2" >&2; exit 1; }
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
  printf '[{"id":8675309,"type":"PipeWire:Interface:Node/3","info":{"props":{"node.name":"blindtext.audio.nulo","media.class":"%s"}}}]\n' "${AUDIO_CLASS:-Audio/Sink}"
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
PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" --ayuda > "$temporary/help"
grep -q 'null sink' "$temporary/help"
# regression: the interactive mode does not exist, neither in the help nor in the behavior.
require_absent 'interactiv' "$temporary/help"
grep -q 'COMMAND' "$temporary/help"
set +e
PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" > "$temporary/no-command" 2>&1 < /dev/null
current_status=$?
set -e
[ "$current_status" -eq 2 ] || { printf 'failure: without a command the exit had to be 2 and was %s\n' "$current_status" >&2; exit 1; }
grep -q 'give a command' "$temporary/no-command"
require_absent 'listo: sumidero' "$temporary/no-command"

export AUDIO_LOG="$temporary/audio.log" AUDIO_CREATED="$temporary/created"
export AUDIO_ROOT_LOG="$temporary/root.log" HOME="$temporary/home"
mkdir "$HOME"

# Run the audio session from nothing, so that no mark of another run counts, and ask for its status.
run_audio() { # EXPECTED_STATUS [VARIABLE=VALUE...]
  rm -f -- "$AUDIO_LOG" "$AUDIO_CREATED" "$AUDIO_ROOT_LOG"
  expected_status=$1
  shift
  current_status=0
  env "$@" PATH="$temporary/bin:$PATH" sh "$root/scripts/audio-null.sh" -- comando-prueba argumento \
    > "$temporary/run" 2>&1 || current_status=$?
  [ "$current_status" -eq "$expected_status" ] || {
    printf 'failure: the exit had to be %s and was %s\n' "$expected_status" "$current_status" >&2
    cat "$temporary/run" >&2
    exit 1
  }
  grep -q '^pipewire$' "$AUDIO_LOG"
}

# The command ran, and its folder went away with it.
require_clean() {
  directory=$(cat "$AUDIO_ROOT_LOG")
  [ -n "$directory" ] && [ ! -e "$directory" ] || { printf 'failure: the temporary folder «%s» was left\n' "$directory" >&2; exit 1; }
}

run_audio 0
require_clean
run_audio 23 AUDIO_EXIT=23
require_clean
# a node with the same name that is not an output is not the sink
run_audio 1 AUDIO_CLASS=Audio/Source
grep -q '^error: .*null sink' "$temporary/run"
[ ! -e "$AUDIO_ROOT_LOG" ] || { printf 'failure: the command ran without a sink\n' >&2; exit 1; }

printf 'passed: syntax, help, needed command, sink checked by JSON, isolated XDG/D-Bus environment, exit status and cleanup\n'
