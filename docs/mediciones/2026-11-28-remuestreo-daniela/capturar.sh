#!/bin/bash
set -euo pipefail
# Run only as a child of scripts/audio-nulo.sh, from the repository root.
out=$1
bin=$2
shift 2
wp=
grab=
limpiar() {
  if [[ -n $grab ]]; then kill -TERM "$grab" 2>/dev/null || true; wait "$grab" 2>/dev/null || true; fi
  if [[ -n $wp ]]; then kill -TERM "$wp" 2>/dev/null || true; wait "$wp" 2>/dev/null || true; fi
}
trap limpiar EXIT
wireplumber >"$out.wireplumber" 2>&1 & wp=$!
python3 -B scripts/grabador-sumidero.py "$out.bloques" --crudo "$out.pcm" --cierre-estricto >"$out.grabador" 2>"$out.grabador.stderr" & grab=$!
for intento in {1..100}; do
  if grep -qx listo "$out.grabador"; then break; fi
  kill -0 "$grab"
  sleep 0.1
done
grep -qx listo "$out.grabador"
timeout --foreground -k 3s 30s "$bin" "$@" >"$out.sonda" 2>"$out.sonda.stderr"
sleep 1
kill -TERM "$grab"
set +e
wait "$grab"
rc=$?
set -e
grab=
printf 'codigo_grabador=%s\n' "$rc"
cat "$out.sonda"
cat "$out.grabador.stderr"
# Do not hide the exit code: check the recorder's diagnostic and the incomplete frame.
