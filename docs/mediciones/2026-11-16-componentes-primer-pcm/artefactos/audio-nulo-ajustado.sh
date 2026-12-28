#!/bin/sh
# Starts a private PipeWire with a null sink for audio tests.

set -u

directorio_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directorio_script/lib/sesion-aislada.sh"

uso() {
  cat <<'EOF'
uso: scripts/audio-nulo.sh [--ayuda] -- COMANDO [ARGUMENTOS...]

levanta un pipewire privado y un sumidero nulo estéreo, ejecuta el comando
indicado y limpia todo al terminar. el comando es obligatorio: no hay modo
interactivo, porque sin terminal propia la shell nace sin entrada.
ctrl+c termina solo los procesos de esta prueba.
EOF
}

case "${1:-}" in
  --ayuda | -h)
    uso
    exit 0
    ;;
  --) shift ;;
esac

[ "$#" -gt 0 ] || sesion_error "indique un comando: scripts/audio-nulo.sh -- COMANDO [ARGUMENTOS...]"

sesion_aislada_preparar audio
case "${BLINDTEXT_AUDIO_QUANTUM:-}" in
  '') ;;
  128 | 1024)
    configuracion_audio=$XDG_CONFIG_HOME/pipewire/pipewire.conf.d
    mkdir -p "$configuracion_audio" || sesion_error "no se pudo preparar el quantum privado"
    [ -n "${PIPEWIRE_CONFIG_DIR:-}" ] || sesion_error "falta configuración base privada"
    cp -R "$PIPEWIRE_CONFIG_DIR/." "$XDG_CONFIG_HOME/pipewire/" || sesion_error "no se pudo copiar la base privada"
    cat > "$configuracion_audio/99-blindtext-quantum.conf" <<EOF
# Private experiment: requested, pending verification in the callback.
context.properties = {
    default.clock.rate = 48000
    default.clock.allowed-rates = [ 48000 ]
    default.clock.quantum = $BLINDTEXT_AUDIO_QUANTUM
    default.clock.min-quantum = $BLINDTEXT_AUDIO_QUANTUM
    default.clock.max-quantum = $BLINDTEXT_AUDIO_QUANTUM
}
EOF
    ;;
  *) sesion_error "BLINDTEXT_AUDIO_QUANTUM debe ser 128 o 1024" ;;
esac
for comando in pipewire pw-cli pw-dump python3; do
  command -v "$comando" >/dev/null 2>&1 || sesion_error "falta el comando requerido: $comando"
done

script_interno=$directorio/ejecutar-audio.sh
cat > "$script_interno" <<'EOF'
#!/bin/sh
set -u

raiz=$1
shift
nombre_sumidero=blindtext.audio.nulo
if [ -n "${BLINDTEXT_AUDIO_QUANTUM:-}" ]; then
  PIPEWIRE_CONFIG_DIR="$XDG_CONFIG_HOME/pipewire" pipewire > "$raiz/pipewire.log" 2>&1 &
else
  pipewire > "$raiz/pipewire.log" 2>&1 &
fi
pid_pipewire=$!
BLINDTEXT_PIPEWIRE_PID=$pid_pipewire
export BLINDTEXT_PIPEWIRE_PID

intentos=0
while [ "$intentos" -lt 100 ]; do
  if pw-cli info 0 >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$pid_pipewire" 2>/dev/null; then
    printf 'error: pipewire terminó antes de aceptar conexiones\n' >&2
    cat "$raiz/pipewire.log" >&2
    exit 1
  fi
  sleep 0.1
  intentos=$((intentos + 1))
done
[ "$intentos" -lt 100 ] || {
  printf 'error: pipewire no respondió dentro de 10 segundos\n' >&2
  cat "$raiz/pipewire.log" >&2
  exit 1
}

if ! pw-cli create-node adapter \
  '{ factory.name=support.null-audio-sink node.name=blindtext.audio.nulo node.description=blindtext_audio_test media.class=Audio/Sink object.linger=true audio.position=[ FL FR ] }'; then
  printf 'error: pipewire no pudo crear el sumidero nulo\n' >&2
  exit 1
fi

sumidero_presente() {
  pw-dump 2>/dev/null | python3 -c '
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
' "$nombre_sumidero"
}

intentos=0
while [ "$intentos" -lt 50 ]; do
  if sumidero_presente; then
    break
  fi
  if ! kill -0 "$pid_pipewire" 2>/dev/null; then
    printf 'error: pipewire terminó antes de registrar el sumidero nulo\n' >&2
    cat "$raiz/pipewire.log" >&2
    exit 1
  fi
  sleep 0.1
  intentos=$((intentos + 1))
done
[ "$intentos" -lt 50 ] || {
  printf 'error: el sumidero nulo no apareció en pw-dump dentro de 5 segundos\n' >&2
  exit 1
}

if [ -n "${BLINDTEXT_AUDIO_QUANTUM:-}" ]; then
  pw-dump | python3 -c '
import json
import sys
esperado = int(sys.argv[1])
objetos = json.load(sys.stdin)
cores = [o for o in objetos if o.get("type") == "PipeWire:Interface:Core"]
if len(cores) != 1:
    raise SystemExit("core privado ambiguo")
p = cores[0].get("info", {}).get("props", {})
settings = [o for o in objetos if o.get("type") == "PipeWire:Interface:Metadata"
            and o.get("props", {}).get("metadata.name") == "settings"]
if len(settings) != 1:
    raise SystemExit("ajustes del servidor ambiguos")
valores = {m["key"]: m["value"] for m in settings[0].get("metadata", [])}
for c in ("clock.quantum", "clock.min-quantum", "clock.max-quantum"):
    if int(valores.get(c, -1)) != esperado:
        raise SystemExit("quantum efectivo incorrecto: " + repr(valores))
if int(valores.get("clock.rate", -1)) != 48000:
    raise SystemExit("frecuencia efectiva incorrecta")
' "$BLINDTEXT_AUDIO_QUANTUM" || exit 1
fi
printf 'listo: sumidero nulo blindtext.audio.nulo\n' 
exec "$@"
EOF
chmod 700 "$script_interno" || sesion_error "no se pudo proteger el script temporal"

sesion_aislada_lanzar audio sh "$script_interno" "$directorio" "$@"
