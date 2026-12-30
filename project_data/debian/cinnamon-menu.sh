# shellcheck shell=sh
# The extension that makes the menu of Cinnamon tell the reader about every program.
menu_extension=blindtext-menu@blindtext
extensions_cinnamon="${XDG_DATA_HOME:-$HOME/.local/share}/cinnamon/extensions"
# The sums of the files that were installed, to know later whether somebody has changed them.
state_menu="$HOME/.config/blindtext/cinnamon-menu"

# Print the sums of both files. It fails if one of them cannot be read.
sum_menu_extension() { # FOLDER
  for file_menu in extension.js metadata.json; do cksum <"$1/$file_menu" || return 1; done 2>/dev/null
}

# Tell whether the files are still the ones of the note. The first notes only had the code, and the other file
# was always the same one then. 2 says that something cannot be read, and 3 that the note is cut.
is_menu_noted() {
  [ -f "$state_menu" ] || return 1
  noted_menu=$(cat -- "$state_menu") || return 2
  [ "$(printf '%s' "$noted_menu" | grep -c '')" -ne 1 ] || noted_menu="$noted_menu
2541130692 258"
  [ "$(printf '%s\n' "$noted_menu" | grep -cxE '[0-9]+ [0-9]+')" -eq 2 ] || return 3
  # without one of the files somebody has changed the extension
  for file_menu in extension.js metadata.json; do
    [ -e "$extensions_cinnamon/$menu_extension/$file_menu" ] || return 1
  done
  sums_menu=$(sum_menu_extension "$extensions_cinnamon/$menu_extension") || return 2
  [ "$sums_menu" = "$noted_menu" ]
}

# Tell whether the files are the ones of this package, or of the versions that left no note.
is_menu_released() { # SOURCE
  sums_menu=$(sum_menu_extension "$extensions_cinnamon/$menu_extension") || return 1
  case $sums_menu in
    "1668335913 2658
2541130692 258" | "2437298455 2928
2541130692 258") return 0 ;;
  esac
  released_menu=$(sum_menu_extension "$1") && [ "$sums_menu" = "$released_menu" ]
}

# Print the extensions of the user with this one added or removed. ACTION is add or remove.
list_extensions() { # ACTION
  gsettings get org.cinnamon enabled-extensions 2>/dev/null | python3 -I -c '
import ast
import sys

action, name = sys.argv[1:]
text = sys.stdin.read().strip().removeprefix("@as ")
names = [entry for entry in ast.literal_eval(text) if entry != name]
print(names + [name] if action == "add" else names)
' "$1" "$menu_extension"
}

# Copy the extension and turn it on. SOURCE is its folder in the package. A copy that fails leaves the
# one that was there, and one that was not installed here, or that somebody has changed, stays.
install_menu_extension() { # SOURCE
  command -v cinnamon >/dev/null 2>&1 || return 0
  folder_menu="$extensions_cinnamon/$menu_extension"
  [ ! -e "$folder_menu" ] || is_menu_noted || is_menu_released "$1" || return 1
  # the copies go in a folder of their own, because the user may have others beside the extension
  mkdir -p "$folder_menu" && stage_menu=$(mktemp -d "${extensions_cinnamon%/*}/.blindtext-menu.XXXXXX") || return 1
  install -m 644 "$1/metadata.json" "$1/extension.js" "$stage_menu/" && publish_menu_extension
  published=$?
  [ "$published" -eq 2 ] || rm -rf -- "${stage_menu:?}"
  if [ "$published" -ne 0 ]; then
    rmdir -- "$folder_menu" 2>/dev/null
    return 1
  fi
  note_menu_extension && enabled=$(list_extensions add) && [ -n "$enabled" ] &&
    gsettings set org.cinnamon enabled-extensions "$enabled"
}

# Note the sums of what is installed, all at once: a cut note would say nothing of the files.
note_menu_extension() {
  mkdir -p "$(dirname -- "$state_menu")" && sum_menu_extension "$folder_menu" >"$state_menu.new" &&
    mv -f -- "$state_menu.new" "$state_menu"
}

# Put both new files in their place, or neither. It fails with 2 if the one of before is only in its copy.
publish_menu_extension() {
  old_menu=$stage_menu/metadata.json.old
  [ ! -e "$folder_menu/metadata.json" ] || cp -p -- "$folder_menu/metadata.json" "$old_menu" || return 1
  mv -f -- "$stage_menu/metadata.json" "$folder_menu/metadata.json" &&
    mv -f -- "$stage_menu/extension.js" "$folder_menu/extension.js" && return 0
  if [ ! -e "$old_menu" ]; then
    rm -f -- "$folder_menu/metadata.json"
  elif ! mv -f -- "$old_menu" "$folder_menu/metadata.json"; then
    echo "No pude devolver la extensión del menú. Su archivo de antes quedó en $old_menu." >&2
    return 2
  fi
  return 1
}

# Turn the extension off and delete its files. One that was not installed here, or that somebody
# has changed, stays with anything else in the folder.
remove_menu_extension() { # SOURCE
  is_menu_noted
  case $? in
    0) ;;
    1) return 0 ;;
    3) is_menu_released "$1" || {
      echo "Dejo la extensión del menú de Cinnamon, porque su registro está cortado y no sé si cambió."
      return 0
    } ;;
    *) return 1 ;;
  esac
  if command -v cinnamon >/dev/null 2>&1; then
    enabled=$(list_extensions remove) && [ -n "$enabled" ] &&
      gsettings set org.cinnamon enabled-extensions "$enabled" || return 1
  fi
  (cd "$extensions_cinnamon/$menu_extension" && rm -f -- extension.js metadata.json) || return 1
  (cd "$HOME/.config/blindtext" && rm -f -- cinnamon-menu)
  rmdir -- "$extensions_cinnamon/$menu_extension" 2>/dev/null || true
}
