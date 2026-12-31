# shellcheck shell=sh
# The folder with what the package gives for the voices, which has a list of its files with their sums. Only
# what is in the list is published: the folder is of a person, who may keep other things in it.
voice_list=files.sha256
# Without any of these the installer would fail half way, or the package would lack a licence.
voice_needed="libRHVoice.so.5 libRHVoice_core.so.10 libonnxruntime.so RHVoice-language-Spanish/language.info
RHVoice-language-Spanish/LICENSE licenses/ONNX-Runtime-LICENSE.txt licenses/ONNX-Runtime-ThirdPartyNotices.txt
licenses/RHVoice-LICENSE.md licenses/SOURCES.txt licenses/gpl-2.0.txt licenses/gpl-3.0.txt"

# Print the names of a list.
voice_names() { # SUMS
  printf '%s\n' "$1" | cut -c 67-
}

# Write the list of a folder that has just been made.
list_voice_files() { # FOLDER
  voice_sums=$(cd -- "$1" && find . -type f -exec sha256sum -- {} +) || return 1
  printf '%s\n' "$voice_sums" | sed 's|  \./|  |' | sort -k 2 >"$1/$voice_list"
}

# Tell whether everything in a list is a file: a pipe would be waited for without an end.
are_files() { # FOLDER SUMS
  voice_wanted=$(voice_names "$2")
  while read -r voice_file; do
    [ -f "$1/$voice_file" ] || return 1
  done <<NAMES
$voice_wanted
NAMES
}

# Tell whether a folder has every file that is needed, as a list says.
check_voice_files() { # FOLDER SUMS
  [ -n "$2" ] && [ -d "$1" ] || return 1
  ! voice_names "$2" | grep -qE '^/|(^|/)\.\.(/|$)' || return 1
  are_files "$1" "$2" || return 1
  (cd -- "$1" && printf '%s\n' "$2" | sha256sum --check --strict --status -) || return 1
  for voice_file in $voice_needed; do
    voice_names "$2" | grep -qxF -- "$voice_file" || return 1
  done
}

# Copy the files of a list and nothing else.
copy_voice_files() { # FOLDER SUMS DESTINATION
  are_files "$1" "$2" || return 1
  voice_wanted=$(voice_names "$2")
  while read -r voice_file; do
    install -D -m 644 -- "$1/$voice_file" "$3/$voice_file" || return 1
  done <<NAMES
$voice_wanted
NAMES
}
