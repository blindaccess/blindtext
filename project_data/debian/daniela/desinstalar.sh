#!/bin/sh
# Removes the Daniela voice and leaves blindtext with eSpeak. Touches nothing else.
set -u
blindtext="$HOME/.local/bin/blindtext"
# Note a step that did not end, and go on with the others.
status=0
leave_pending() {
  echo "$1"
  status=1
}
# Remove files, or with -r the folders of the installer, and check that they are gone. A folder in
# the place of a file is not of the installer.
remove() {
  recursive=
  if [ "$1" = -r ]; then
    recursive=-r
    shift
  fi
  for path in "$@"; do
    rm -f $recursive -- "$path"
    if [ -e "$path" ] || [ -L "$path" ]; then leave_pending "No pude borrar $path."; fi
  done
}
# A reader that failed was wanted, so it also has to speak at the end.
was_wanted=0
if systemctl --user is-active --quiet blindtext 2>/dev/null ||
  systemctl --user is-failed --quiet blindtext 2>/dev/null; then
  was_wanted=1
fi
if [ -x "$blindtext" ]; then
  "$blindtext" config set voice espeak >/dev/null || leave_pending "No se pudo volver la preferencia a eSpeak."
  "$blindtext" config set daniela-device cpu >/dev/null || leave_pending "No se pudo volver el dispositivo de Daniela al procesador."
fi
# The package of the reader notes this library when it brings it for the other voices of Piper. Then it is of
# that package from now on, with the bytes that it has.
runtime="$HOME/.local/lib/blindtext/libonnxruntime.so"
voice_record="$HOME/.config/blindtext/voice-files"
shared=1
if [ -e "$voice_record" ]; then
  grep -qF -- "  $runtime" "$voice_record"
  shared=$?
fi
case "$shared" in
  0)
    if [ -f "$runtime" ] && sum=$(sha256sum <"$runtime"); then
      printf '%s  %s\n' "${sum%% *}" "$runtime" >>"$voice_record"
    fi
    ;;
  1) remove "$runtime" ;;
  # without knowing it, the other voices keep it
  *) leave_pending "No pude leer $voice_record, así que dejé la biblioteca de las voces." ;;
esac
# Remove the check that repeats the measurement and its tools.
systemctl --user disable --quiet blindtext-voice-check.service 2>/dev/null
remove "$HOME/.config/systemd/user/blindtext-voice-check.service"
remove -r "$HOME/.local/lib/blindtext/daniela"
# Remove the OpenVINO plugin, which only Daniela uses.
remove -r "$HOME/.local/lib/blindtext/openvino"
rmdir "$HOME/.local/lib/blindtext" 2>/dev/null
# Remove the installed voice and active profile using the installer's path rules.
case "${XDG_DATA_HOME:-}" in
  /*) project_data=$XDG_DATA_HOME ;;
  *) project_data=$HOME/.local/share ;;
esac
case "${XDG_STATE_HOME:-}" in
  /*) state_directory=$XDG_STATE_HOME ;;
  *) state_directory=$HOME/.local/state ;;
esac
voice="$project_data/blindtext/voces/es_AR-daniela-high"
remove "$voice/transmision/es_AR-daniela-high.encoder.onnx" "$voice/transmision/es_AR-daniela-high.decoder.onnx"
# A whole model of the user also needs this file.
[ -e "$voice/es_AR-daniela-high.onnx" ] || remove "$voice/es_AR-daniela-high.onnx.json"
rmdir -- "$voice/transmision" "$voice" 2>/dev/null
remove "$state_directory/blindtext/voices/es_AR-daniela-high/hardware_profile.toml" \
  "$state_directory/blindtext/voices/es_AR-daniela-high/measured.toml"
if [ "$was_wanted" -eq 1 ]; then
  echo "Reiniciando el lector."
  systemctl --user reset-failed blindtext 2>/dev/null
  if ! systemctl --user restart blindtext || ! sleep 3 || ! systemctl --user is-active --quiet blindtext; then
    leave_pending "El lector no arrancó. Apretá Alt+F2, escribí orca --replace y apretá Enter."
  fi
fi
if [ "$status" -eq 0 ]; then
  echo "Listo. Daniela quedó desinstalada y blindtext vuelve a eSpeak."
else
  echo "La desinstalación de Daniela quedó a medias. Volvé a correr ./desinstalar.sh."
fi
exit "$status"
