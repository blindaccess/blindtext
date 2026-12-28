# shellcheck shell=sh
# What the voices of the user need: the libraries that load them, the Spanish of RHVoice and a folder in
# plain sight. The reader speaks without any of it, so nothing here stops an installation.
voice_libraries="${HOME:?}/.local/lib/blindtext"
# The reader does not follow a relative path, which would be another folder each time.
case "${XDG_DATA_HOME:-}" in
  /*) voice_data="$XDG_DATA_HOME/blindtext/voces" ;;
  *) voice_data="$HOME/.local/share/blindtext/voces" ;;
esac
voice_language="$voice_data/RHVoice-language-Spanish"
voice_folder="$HOME/BlindText"
rhvoice_files="libRHVoice.so.5 libRHVoice_core.so.10"
voice_runtime="$voice_libraries/libonnxruntime.so"
# What was installed, one file in each line after its sum. The uninstaller of Daniela reads it too.
voice_record="$HOME/.config/blindtext/voice-files"

# Print the line of a file with these contents.
record_line() { # CONTENTS FILE
  voice_sum=$(sha256sum <"$1") && printf '%s  %s\n' "${voice_sum%% *}" "$2"
}

# Tell whether a file is as an installation left it. Any other one is of the user.
is_recorded() { # FILE
  [ -f "$1" ] && voice_line=$(record_line "$1" "$1") && grep -qsxF -- "$voice_line" "$voice_record"
}

# Give a file its place in one step, because the reader may have the one before open, and note it.
place_file() { # SOURCE DESTINATION
  voice_line=$(record_line "$1" "$2") || return 1
  printf '%s\n' "$voice_line" | tee -a -- "$voice_record" >>"$voice_record.new" || return 1
  ! cmp -s -- "$1" "$2" || return 0
  voice_copy=$(mktemp "$2.XXXXXX") || return 1
  if ! install -m 644 -- "$1" "$voice_copy" || ! mv -fT -- "$voice_copy" "$2"; then
    rm -f -- "$voice_copy"
    return 1
  fi
}

# The same, unless the user has another file there.
offer_file() { # SOURCE DESTINATION
  if [ -e "$2" ] || [ -L "$2" ]; then
    cmp -s -- "$1" "$2" || is_recorded "$2" || return 0
  fi
  place_file "$1" "$2"
}

# Remove what an installation left, except the libraries and the files that KEPT also has.
remove_recorded() { # [KEPT]
  voice_status=0
  while read -r _ voice_file; do
    case "$voice_file" in "$voice_libraries"/*) continue ;; esac
    if [ -n "${1:-}" ] && cut -d ' ' -f 3- <"$1" | grep -qxF -- "$voice_file"; then continue; fi
    ! is_recorded "$voice_file" || rm -f -- "$voice_file" || voice_status=1
  done <"$voice_record"
  return "$voice_status"
}

# Put the Spanish of RHVoice file by file, because the user may have a dictionary among them.
place_language() { # FOLDER_OF_THE_PACKAGE
  voice_files=$(cd -- "$1" && find . -type f) || return 1
  while read -r voice_file; do
    voice_file=${voice_file#./}
    mkdir -p -- "$(dirname -- "$voice_language/$voice_file")" &&
      offer_file "$1/$voice_file" "$voice_language/$voice_file" || return 1
  done <<FILES
$voice_files
FILES
}

install_voice_support() { # FOLDER_OF_THE_PACKAGE
  [ -d "$1" ] || return 0
  mkdir -p -- "$voice_libraries" "$voice_data" "$voice_folder" "${voice_record%/*}" || return 1
  { : >"$voice_record.new" && : >>"$voice_record"; } || return 1
  for library in $rhvoice_files "${voice_runtime##*/}"; do
    place_file "$1/$library" "$voice_libraries/$library" || return 1
  done
  place_language "$1/${voice_language##*/}" || return 1
  offer_file "$1/LEEME.txt" "$voice_folder/LEEME.txt" || return 1
  # what only a version before had
  remove_recorded "$voice_record.new" && mv -f -- "$voice_record.new" "$voice_record"
}

# Whatever the user added or changed stays. The library that Daniela also uses goes away with her.
remove_voice_support() {
  [ -f "$voice_record" ] || return 0
  remove_recorded || return 1
  for library in $rhvoice_files; do
    rm -f -- "${voice_libraries:?}/${library:?}" || return 1
  done
  [ -d "$voice_libraries/daniela" ] || rm -f -- "${voice_runtime:?}" || return 1
  [ ! -d "$voice_language" ] || find "$voice_language" -depth -type d -exec rmdir -- {} + 2>/dev/null
  for folder in "$voice_libraries" "$voice_data" "$voice_folder"; do
    rmdir -- "$folder" 2>/dev/null
  done
  rm -f -- "$voice_record" "$voice_record.new"
}
