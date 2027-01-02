#!/bin/sh
# Removes the Daniela voice and leaves blindtext with eSpeak. Touches nothing else.
set -u
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 1
# shellcheck source=../recorded-files.sh
. "$here/recorded-files.sh" || exit 1
blindtext="$HOME/.local/bin/blindtext"
record="$HOME/.config/blindtext/daniela-files"
plugin_record="$HOME/.config/blindtext/openvino-files"
voice_record="$HOME/.config/blindtext/voice-files"
# Note a step that did not end, and go on with the others.
status=0
leave_pending() {
  echo "$1"
  status=1
}
# Remove files and check that they are gone. A folder in the place of one is not of the installer.
remove() {
  for path in "$@"; do
    rm -f -- "$path"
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
# Every file that the installer leaves, in the paths that it uses.
library="$HOME/.local/lib/blindtext"
runtime="$library/libonnxruntime.so"
# The same folder of units as the installer of the reader.
case "${XDG_CONFIG_HOME:-}" in
  /*) units=$XDG_CONFIG_HOME/systemd/user ;;
  *) units=$HOME/.config/systemd/user ;;
esac
unit="$units/blindtext-voice-check.service"
case "${XDG_DATA_HOME:-}" in
  /*) project_data=$XDG_DATA_HOME ;;
  *) project_data=$HOME/.local/share ;;
esac
case "${XDG_STATE_HOME:-}" in
  /*) state_directory=$XDG_STATE_HOME ;;
  *) state_directory=$HOME/.local/state ;;
esac
voice="$project_data/blindtext/voces/es_AR-daniela-high"
state_directory="$state_directory/blindtext/voices/es_AR-daniela-high"
tools="choose-daniela-device.py hardware_profile.py install-voice-files.py measure-piper-profile.py
  openvino_devices.py piper_benchmark piper_profile_metadata.py sample_statistics.py summarize-piper-benchmark.py"

plugin="cache.json libhwloc.so.15 libonnxruntime_providers_openvino_plugin.so libopenvino.so.2651
  libopenvino_auto_batch_plugin.so libopenvino_auto_plugin.so libopenvino_hetero_plugin.so
  libopenvino_intel_cpu_plugin.so libopenvino_intel_gpu_plugin.so libopenvino_intel_npu_plugin.so
  libopenvino_ir_frontend.so.2651 libopenvino_onnx_frontend.so.2651 libtbb.so.12 libtbbbind_2_5.so.3
  libtbbmalloc.so.2 libtbbmalloc_proxy.so.2 third-party-programs.txt"
# One path for each argument, without breaking the ones with spaces.
set -- "$runtime" "$unit" "$voice/es_AR-daniela-high.onnx.json" \
  "$voice/transmision/es_AR-daniela-high.encoder.onnx" "$voice/transmision/es_AR-daniela-high.decoder.onnx"
for tool in $tools; do
  set -- "$@" "$library/daniela/$tool"
done

# The installations from before left no record. A file is theirs only with the contents that some version
# published, because its name can also be the one of a file of the user.
adopt_files() { # RECORD FILE...
  adopting=$1
  shift
  [ ! -e "$adopting" ] || return 0
  mkdir -p -- "${adopting%/*}" && adopted_list=$(mktemp "$adopting.XXXXXX") || return 1
  if ! list_adopted "$@" || ! mv -f -- "$adopted_list" "$adopting"; then
    rm -f -- "$adopted_list"
    return 1
  fi
}

# Write the lines of the files that some version published.
list_adopted() { # FILE...
  for path in "$@"; do
    [ -f "$path" ] && [ ! -L "$path" ] || continue
    older_line=$(record_line "$path" "${path##*/}") || return 1
    if grep -qxF -- "$older_line" "$here/older-files"; then
      record_line "$path" "$path" >>"$adopted_list" || return 1
    else
      echo "Dejé $path, porque no sé si lo puso este instalador."
    fi
  done
}

# The package of the reader notes the library when the other voices of Piper use it. Then it stays, and it is of
# that package from now on, unless the user has put another one.
keep_library() {
  [ -e "$voice_record" ] || return 0
  shared=0
  grep -qF -- "  $runtime" "$voice_record" || shared=$?
  [ "$shared" -le 1 ] || return 1
  [ "$shared" -eq 0 ] || return 0
  printf -- '-  %s\n' "$runtime" >>"$kept_list" || return 1
  is_recorded "$record" "$runtime"
  case $? in
    0) record_line "$runtime" "$runtime" >>"$voice_record" ;;
    1) ;;
    *) return 1 ;;
  esac
}

# Remove what is as it was installed. A whole model of the user also needs the file with its data.
remove_files() {
  adopt_files "$record" "$@" && kept_list=$(mktemp "$record.XXXXXX") || return 1
  remove_unkept "$@"
  unkept_status=$?
  rm -f -- "$kept_list"
  return "$unkept_status"
}

# Remove the files that nothing else needs.
remove_unkept() { # FILE...
  keep_library || return 1
  [ ! -e "$voice/es_AR-daniela-high.onnx" ] ||
    printf -- '-  %s\n' "$voice/es_AR-daniela-high.onnx.json" >>"$kept_list" || return 1
  remove_recorded "$record" "$kept_list" && end_record "$record" "$@"
}

# Remove the OpenVINO plugin, which only Daniela uses. Without its main library it was never installed, and what
# is in its folder is of the user.
remove_plugin() {
  main_plugin="$library/openvino/libonnxruntime_providers_openvino_plugin.so"
  [ -e "$plugin_record" ] || [ -e "$main_plugin" ] || return 0
  set --
  for name in $plugin; do
    set -- "$@" "$library/openvino/$name"
  done
  adopt_files "$plugin_record" "$@" && plugin_folders=$(folders_of "$plugin_record") &&
    remove_recorded "$plugin_record" && end_record "$plugin_record" "$@" || return 1
  # the installer made them, and does not install over one that is there
  while read -r folder; do
    [ -z "$folder" ] || rmdir -- "$folder" 2>/dev/null
  done <<FOLDERS
$plugin_folders
FOLDERS
  return 0
}

# Print the folders of the files of a record.
folders_of() { # RECORD
  while read -r _ noted_file; do
    case $noted_file in /*) dirname -- "$noted_file" ;; esac
  done <"$1" | sort -u
}

# With a record, only the service that this installer left is disabled: another one of that name is of the user.
if [ ! -e "$record" ] || is_recorded "$record" "$unit"; then
  systemctl --user disable --quiet blindtext-voice-check.service 2>/dev/null
fi
remove_files "$@" || leave_pending "No pude quitar todos los archivos de Daniela."
remove_plugin || leave_pending "No pude quitar todos los archivos de OpenVINO."
remove "$state_directory/hardware_profile.toml" "$state_directory/measured.toml"
# A folder with something of the user stays.
rmdir -- "$library/daniela" "$library/openvino" "$library" "$voice/transmision" "$voice" 2>/dev/null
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
