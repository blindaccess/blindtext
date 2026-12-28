# shellcheck shell=sh
# The folder with what the package gives for the voices, which has a list of its files with their sums. Only
# what is in the list is published: the folder is of a person, who may keep other things in it.
voice_list=files.sha256
# Without any of these the installer would fail half way, or the package would lack a licence.
voice_needed="libRHVoice.so.5 libRHVoice_core.so.10 libonnxruntime.so RHVoice-language-Spanish/language.info
RHVoice-language-Spanish/LICENSE licenses/ONNX-Runtime-LICENSE.txt licenses/ONNX-Runtime-ThirdPartyNotices.txt
licenses/RHVoice-LICENSE.md licenses/SOURCES.txt licenses/gpl-2.0.txt licenses/gpl-3.0.txt"

# Print the names of the list.
voice_names() { # FOLDER
  cut -c 67- <"$1/$voice_list"
}

# Write the list of a folder that has just been made.
list_voice_files() { # FOLDER
  voice_sums=$(cd -- "$1" && find . -type f -exec sha256sum -- {} +) || return 1
  printf '%s\n' "$voice_sums" | sed 's|  \./|  |' | sort -k 2 >"$1/$voice_list"
}

# Tell whether a folder has every file that is needed, as it was made.
check_voice_files() { # FOLDER
  [ -f "$1/$voice_list" ] && (cd -- "$1" && sha256sum --check --strict --status -- "$voice_list") || return 1
  ! voice_names "$1" | grep -qE '^/|(^|/)\.\.(/|$)' || return 1
  for voice_file in $voice_needed; do
    voice_names "$1" | grep -qxF -- "$voice_file" || return 1
  done
}

# Copy the files of the list and nothing else.
copy_voice_files() { # FOLDER DESTINATION
  voice_names "$1" >"$2.names" || return 1
  while read -r voice_file; do
    install -D -m 644 -- "$1/$voice_file" "$2/$voice_file" || return 1
  done <"$2.names"
  rm -f -- "$2.names"
}
