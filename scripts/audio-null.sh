#!/bin/sh
# Starts a private PipeWire with a null sink for audio tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
uso: scripts/audio-null.sh [--ayuda] -- COMANDO [ARGUMENTOS...]

levanta un pipewire privado y un sumidero nulo estéreo, ejecuta el comando
indicado y limpia todo al terminar. el comando es obligatorio: sin terminal
propia, una shell nacería sin entrada.
ctrl+c termina solo los procesos de esta prueba.
EOF
}

case "${1:-}" in
  --ayuda | -h)
    usage_text
    exit 0
    ;;
  --) shift ;;
esac

[ "$#" -gt 0 ] || session_error "indique un comando: scripts/audio-null.sh -- COMANDO [ARGUMENTOS...]"

session_isolated_prepare audio
for reader_command in pipewire pw-cli pw-dump python3; do
  command -v "$reader_command" >/dev/null 2>&1 || session_error "falta el comando requerido: $reader_command"
done

script_internal=$directory/ejecutar-audio.sh
cat > "$script_internal" <<'EOF'
#!/bin/sh
set -u

root=$1
shift
sink_name=blindtext.audio.nulo
pipewire > "$root/pipewire.log" 2>&1 &
pipewire_pid=$!
BLINDTEXT_PIPEWIRE_PID=$pipewire_pid
export BLINDTEXT_PIPEWIRE_PID

# Each question has its own limit, because a server that stops would keep it for ever.
preparation_end=$(($(date +%s) + 20))
attempts=0
while [ "$attempts" -lt 100 ] && [ "$(date +%s)" -lt "$preparation_end" ]; do
  if timeout -k 1 2 pw-cli info 0 >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$pipewire_pid" 2>/dev/null; then
    printf 'error: pipewire terminó antes de aceptar conexiones\n' >&2
    cat "$root/pipewire.log" >&2
    exit 1
  fi
  sleep 0.1
  attempts=$((attempts + 1))
done
timeout -k 1 2 pw-cli info 0 >/dev/null 2>&1 || {
  printf 'error: pipewire no respondió a tiempo\n' >&2
  cat "$root/pipewire.log" >&2
  exit 1
}

if ! timeout -k 1 5 pw-cli create-node adapter \
  '{ factory.name=support.null-audio-sink node.name=blindtext.audio.nulo node.description=blindtext_audio_test media.class=Audio/Sink object.linger=true audio.position=[ FL FR ] }'; then
  printf 'error: pipewire no pudo crear el sumidero nulo\n' >&2
  exit 1
fi

sink_present() {
  timeout -k 1 2 pw-dump 2>/dev/null | python3 -c '
import json
import sys

try:
    objects = json.load(sys.stdin)
except (ValueError, OSError):
    raise SystemExit(1)

for item in objects:
    if not isinstance(item, dict):
        continue
    if not item.get("type", "").startswith("PipeWire:Interface:Node"):
        continue
    props = item.get("info", {}).get("props", {})
    if props.get("node.name") == sys.argv[1] and props.get("media.class") == "Audio/Sink":
        raise SystemExit(0)
raise SystemExit(1)
' "$sink_name"
}

attempts=0
while [ "$attempts" -lt 50 ] && [ "$(date +%s)" -lt "$preparation_end" ]; do
  if sink_present; then
    break
  fi
  if ! kill -0 "$pipewire_pid" 2>/dev/null; then
    printf 'error: pipewire terminó antes de registrar el sumidero nulo\n' >&2
    cat "$root/pipewire.log" >&2
    exit 1
  fi
  sleep 0.1
  attempts=$((attempts + 1))
done
sink_present || {
  printf 'error: el sumidero nulo no apareció en pw-dump a tiempo\n' >&2
  exit 1
}

# A computer with a sound card would take it for the output, and the test would be heard.
mkdir -p "$root/wireplumber/wireplumber.conf.d" || exit 1
cat >"$root/wireplumber/wireplumber.conf.d/90-no-hardware.conf" <<'CONF' || exit 1
wireplumber.profiles = {
  main = { hardware.audio = disabled, hardware.bluetooth = disabled, hardware.video-capture = disabled }
}
CONF
WIREPLUMBER_CONFIG_DIR="$root/wireplumber:/etc/wireplumber:/usr/share/wireplumber"
export WIREPLUMBER_CONFIG_DIR

printf 'listo: sumidero nulo blindtext.audio.nulo\n'
exec "$@"
EOF
chmod 700 "$script_internal" || session_error "no se pudo proteger el script temporal"

session_isolated_launch audio sh "$script_internal" "$directory" "$@"
