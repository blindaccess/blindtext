# shellcheck shell=sh
# What the voices of the user need: the libraries that load them, the Spanish of RHVoice and a folder in
# plain sight. The reader speaks without any of it, so nothing here stops an installation. It needs
# recorded-files.sh.
voice_libraries="${HOME:?}/.local/lib/blindtext"
# The reader does not follow a relative path, which would be another folder each time.
case "${XDG_DATA_HOME:-}" in
  /*) voice_data="$XDG_DATA_HOME/blindtext/voces" ;;
  *) voice_data="$HOME/.local/share/blindtext/voces" ;;
esac
voice_language="$voice_data/RHVoice-language-Spanish"
voice_folder="$HOME/BlindText"
voice_files="libRHVoice.so.5 libRHVoice_core.so.10 libonnxruntime.so"
# What was installed. The uninstaller of Daniela reads it too, because she shares a library.
voice_record="$HOME/.config/blindtext/voice-files"

# Put the Spanish of RHVoice file by file, because the user may have a dictionary among them.
place_language() { # FOLDER_OF_THE_PACKAGE
  language_files=$(cd -- "$1" && find . -type f) || return 1
  while read -r language_file; do
    language_file=${language_file#./}
    mkdir -p -- "$(dirname -- "$voice_language/$language_file")" &&
      offer_file "$voice_record" 644 "$1/$language_file" "$voice_language/$language_file" || return 1
  done <<FILES
$language_files
FILES
}

install_voice_support() { # FOLDER_OF_THE_PACKAGE
  [ -d "$1" ] || return 0
  mkdir -p -- "$voice_libraries" "$voice_data" "$voice_folder" "${voice_record%/*}" || return 1
  recorded_new=$voice_record.new
  : >"$recorded_new" || return 1
  for library in $voice_files; do
    offer_file "$voice_record" 644 "$1/$library" "$voice_libraries/$library" || return 1
  done
  place_language "$1/${voice_language##*/}" || return 1
  offer_file "$voice_record" 644 "$1/LEEME.txt" "$voice_folder/LEEME.txt" || return 1
  # what only a version before had
  remove_recorded "$voice_record" "$recorded_new" && mv -f -- "$recorded_new" "$voice_record"
}

# Whatever the user added or changed stays. The library that Daniela also uses goes away with her.
remove_voice_support() {
  [ -e "$voice_record" ] || return 0
  voice_kept=
  if [ -d "$voice_libraries/daniela" ]; then
    voice_kept=$voice_record.kept
    printf -- '-  %s\n' "$voice_libraries/libonnxruntime.so" >"$voice_kept" || return 1
  fi
  remove_recorded "$voice_record" "$voice_kept" || return 1
  [ ! -d "$voice_language" ] || find "$voice_language" -depth -type d -exec rmdir -- {} + 2>/dev/null
  for folder in "$voice_libraries" "$voice_data" "$voice_folder"; do
    rmdir -- "$folder" 2>/dev/null
  done
  rm -f -- "$voice_record" "$voice_record.new" "$voice_record.kept"
}
