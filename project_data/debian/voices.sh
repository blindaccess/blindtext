# shellcheck shell=sh
# What the voices of the user need: the libraries that load them, the Spanish of RHVoice and a folder in
# plain sight. The reader speaks without any of it, so nothing here stops an installation.
voice_libraries="${HOME:?}/.local/lib/blindtext"
voice_data="${XDG_DATA_HOME:-$HOME/.local/share}/blindtext/voces"
voice_language="$voice_data/RHVoice-language-Spanish"
voice_folder="$HOME/BlindText"
voice_note="$voice_folder/LEEME.txt"
rhvoice_files="libRHVoice.so.5 libRHVoice_core.so.10"

# Give a file its place in one step, because the reader may have the one before open.
replace_file() { # SOURCE DESTINATION
  ! cmp -s -- "$1" "$2" || return 0
  install -m 644 -- "$1" "$2.new" && mv -fT -- "$2.new" "$2"
}

install_voice_support() { # FOLDER_OF_THE_PACKAGE
  [ -d "$1" ] || return 0
  mkdir -p -- "$voice_libraries" "$voice_data" || return 1
  for library in $rhvoice_files libonnxruntime.so; do
    replace_file "$1/$library" "$voice_libraries/$library" || return 1
  done
  # the folder is new each time, so that nothing of another version stays in it
  rm -rf -- "${voice_language:?}.new" &&
    cp -R -- "$1/${voice_language##*/}" "$voice_language.new" &&
    rm -rf -- "${voice_language:?}" &&
    mv -T -- "$voice_language.new" "$voice_language" || return 1
  mkdir -p -- "$voice_folder" && replace_file "$1/LEEME.txt" "$voice_note"
}

# The voices of the user stay. The library that Daniela also uses goes away with her.
remove_voice_support() { # FOLDER_OF_THE_PACKAGE
  for library in $rhvoice_files; do
    rm -f -- "${voice_libraries:?}/${library:?}"
  done
  [ -d "$voice_libraries/daniela" ] || rm -f -- "${voice_libraries:?}/libonnxruntime.so"
  rm -rf -- "${voice_language:?}"
  ! cmp -s -- "$1/LEEME.txt" "$voice_note" || rm -f -- "${voice_note:?}"
  for folder in "$voice_libraries" "$voice_data" "$voice_folder"; do
    rmdir -- "$folder" 2>/dev/null
  done
  for library in $rhvoice_files; do
    [ ! -e "$voice_libraries/$library" ] || return 1
  done
  [ ! -e "$voice_language" ]
}
