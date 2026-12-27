#!/bin/sh
# Installs the Daniela voice for blindtext: the ONNX Runtime library and the already-split voice, in
# the user's folder, and leaves the preference `voz = "daniela"`. It does not ask for a password nor
# touch the system. Run from the unzipped folder, with the everyday user.
set -u
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 1
[ "$(id -u)" -ne 0 ] || { echo "Corré el instalador con tu usuario, no como root."; exit 1; }
blindtext="$HOME/.local/bin/blindtext"
[ -x "$blindtext" ] || { echo "Primero instalá blindtext con su propio paquete; después, este."; exit 1; }
library="$HOME/.local/lib/blindtext"
# Resolve the same absolute data path as the reader and the download installer.
case "${XDG_DATA_HOME:-}" in
  /*) project_data=$XDG_DATA_HOME ;;
  *) project_data=$HOME/.local/share ;;
esac
voices="$project_data/blindtext/voces/es_AR-daniela-high"
# Qualify the default CPU configuration before replacing any voice files or preferences.
case "${XDG_STATE_HOME:-}" in
  /*) state_directory=$XDG_STATE_HOME ;;
  *) state_directory=$HOME/.local/state ;;
esac
state_directory="$state_directory/blindtext/voices/es_AR-daniela-high"
mkdir -p "$state_directory" || exit 1
measurement_run=$(mktemp -d "$state_directory/measurement.XXXXXXXX") || exit 1
echo "Mido a Daniela en este procesador. Tarda unos dos minutos."
python3 -E -B "$here/benchmark/measure-piper-profile.py" \
  --benchmark-executable "$here/benchmark/piper_benchmark" \
  --runtime "$here/onnxruntime/libonnxruntime.so.1.31.1" \
  --voice-directory "$here/voz" --output "$measurement_run/results" \
  --repetitions 4 --max-rtf-ppm 800000
measurement_status=$?
if [ "$measurement_status" -ne 0 ]; then
  if [ "$measurement_status" -eq 1 ]; then
    echo "Este procesador no llega a la velocidad que Daniela necesita."
  else
    echo "La medición de la voz no pudo terminar."
  fi
  echo "Tu voz de ahora sigue funcionando."
  echo "Los registros de la medición están en $measurement_run"
  exit 1
fi
# Activate the measured files and the voice preference together.
python3 -Es -B "$here/benchmark/install-voice-files.py" "$here" "$library" "$voices" \
  "$state_directory" "$measurement_run/results/hardware_profile.toml" "$blindtext" || exit 1
# Keep the measuring tools, so that a change of machine, driver or voice is measured again.
tools="$library/daniela"
rm -rf "$tools"
mkdir -p "$tools" && cp "$here/benchmark/"*.py "$here/benchmark/piper_benchmark" "$tools/" || exit 1
install -m 600 "$measurement_run/results/measured.toml" "$state_directory/measured.toml" || exit 1
# The device may already be saved when something fails after it, so the processor is saved again.
device_status=0
if ! python3 -E -B "$tools/choose-daniela-device.py" --if-changed --choose-voice; then
  if "$blindtext" config set daniela-device cpu >/dev/null; then
    echo "No pude elegir el dispositivo. Daniela va a usar el procesador."
  else
    echo "No pude elegir el dispositivo ni guardar el procesador."
    echo "Para verlo: blindtext config lista"
    device_status=1
  fi
fi
# Without this library Daniela speaks, but she does not reach the highest speeds.
python3 -I -c 'import ctypes
try: ctypes.CDLL("librubberband.so.2")
except OSError: ctypes.CDLL("librubberband.so.3")' 2>/dev/null || {
  echo "Para que Daniela hable rápido falta la biblioteca Rubber Band. En Debian se instala con:"
  echo "sudo apt install librubberband2"
}
units="$HOME/.config/systemd/user"
mkdir -p "$units" && install -m 644 "$here/benchmark/blindtext-voice-check.service" "$units/" || exit 1
systemctl --user daemon-reload 2>/dev/null
systemctl --user enable --quiet blindtext-voice-check.service 2>/dev/null \
  || echo "Daniela no se va a volver a medir sola si cambia el equipo o un controlador."
# Start the reader again and check that it stays.
restart_reader() {
  systemctl --user reset-failed blindtext 2>/dev/null
  systemctl --user restart blindtext && sleep 3 && systemctl --user is-active --quiet blindtext
}
# Require a successful restart before announcing a completed installation. A reader that was
# speaking goes on speaking, with the voice that needs nothing else.
if systemctl --user is-active --quiet blindtext 2>/dev/null; then
  echo "Reiniciando el lector para que hable con Daniela."
  if restart_reader; then
    echo "El lector quedó andando. Si Daniela no se pudiera cargar, el lector lo dice y sigue con eSpeak."
  else
    echo "El lector no quedó andando con Daniela. Vuelvo a eSpeak."
    "$blindtext" config set voice espeak >/dev/null || echo "No se pudo volver la preferencia a eSpeak."
    if restart_reader; then
      echo "El lector volvió a hablar con eSpeak."
    else
      echo "El lector no arrancó. Apretá Alt+F2, escribí orca --replace y apretá Enter."
    fi
    exit 1
  fi
fi
echo "Listo. Daniela quedó instalada."
exit "$device_status"
