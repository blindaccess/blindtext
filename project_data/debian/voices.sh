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
# What Daniela installed.
daniela_record="$HOME/.config/blindtext/daniela-files"

# Tell whether Daniela is there. The installations from before left no record, and an empty one is of a voice that
# was removed.
has_daniela() {
  if [ -e "$daniela_record" ]; then
    [ -s "$daniela_record" ]
  else
    [ -e "$voice_libraries/daniela/piper_benchmark" ]
  fi
}

# Note that the voices of this package also use the library that Daniela left, so that it stays without her.
share_library() {
  shared_library="$voice_libraries/libonnxruntime.so"
  has_daniela && [ -f "$shared_library" ] || return 0
  if [ -e "$daniela_record" ]; then
    is_recorded "$daniela_record" "$shared_library"
    case $? in 0) ;; 1) return 0 ;; *) return 1 ;; esac
  fi
  record_line "$shared_library" "$shared_library" >>"$voice_record"
}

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

# It runs apart, so that its second record is not the one of the next files.
install_voice_support() ( # FOLDER_OF_THE_PACKAGE
  [ -d "$1" ] || return 0
  mkdir -p -- "$voice_libraries" "$voice_data" "$voice_folder" "${voice_record%/*}" || return 1
  recorded_new=$voice_record.new
  : >"$recorded_new" && share_library || return 1
  for library in $voice_files; do
    # Daniela was measured with her own library, so it is not replaced
    if [ "$library" = libonnxruntime.so ] && has_daniela && [ -e "$voice_libraries/$library" ]; then
      is_recorded "$voice_record" "$voice_libraries/$library"
      case $? in
        0) record_line "$voice_libraries/$library" "$voice_libraries/$library" >>"$recorded_new" || return 1 ;;
        1) ;;
        *) return 1 ;;
      esac
      continue
    fi
    offer_file "$voice_record" 644 "$1/$library" "$voice_libraries/$library" || return 1
  done
  place_language "$1/${voice_language##*/}" || return 1
  offer_file "$voice_record" 644 "$1/LEEME.txt" "$voice_folder/LEEME.txt" || return 1
  # what only a version before had
  remove_recorded "$voice_record" "$recorded_new" && mv -f -- "$recorded_new" "$voice_record"
)

# Whatever the user added or changed stays. The library that Daniela also uses goes away with her.
remove_voice_support() {
  [ -e "$voice_record" ] || return 0
  voice_kept=
  if has_daniela; then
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
