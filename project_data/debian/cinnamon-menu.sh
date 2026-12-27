# The extension that makes the menu of Cinnamon tell the reader about every program.
menu_extension=blindtext-menu@blindtext
extensions_cinnamon="${XDG_DATA_HOME:-$HOME/.local/share}/cinnamon/extensions"
# The sum of the code that was installed, to know later whether somebody has changed it.
state_menu="$HOME/.config/blindtext/cinnamon-menu"

sum_menu_extension() {
  cksum <"$extensions_cinnamon/$menu_extension/extension.js" 2>/dev/null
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

# Tell whether the folder is the one of this package.
owns_menu_extension() {
  grep -q '"name": "Speaking menu for screen readers"' \
    "$extensions_cinnamon/$menu_extension/metadata.json" 2>/dev/null
}

# Copy the extension and turn it on. SOURCE is its folder in the package. A copy that fails leaves the
# one that was there, and the folder of somebody else is not touched.
install_menu_extension() { # SOURCE
  command -v cinnamon >/dev/null 2>&1 || return 0
  folder_menu="$extensions_cinnamon/$menu_extension"
  [ ! -e "$folder_menu" ] || owns_menu_extension || return 1
  mkdir -p "$folder_menu" &&
    install -m 644 "$1/metadata.json" "$folder_menu/metadata.json.new" &&
    install -m 644 "$1/extension.js" "$folder_menu/extension.js.new" &&
    mv -f -- "$folder_menu/metadata.json.new" "$folder_menu/metadata.json" &&
    mv -f -- "$folder_menu/extension.js.new" "$folder_menu/extension.js" ||
    { clean_menu_copies; return 1; }
  mkdir -p "$(dirname -- "$state_menu")" && sum_menu_extension >"$state_menu" &&
    enabled=$(list_extensions add) && [ -n "$enabled" ] &&
    gsettings set org.cinnamon enabled-extensions "$enabled"
}

# Leave nothing of a copy that failed, so that it can be tried again.
clean_menu_copies() {
  (cd "$extensions_cinnamon/$menu_extension" && rm -f -- extension.js.new metadata.json.new)
  rmdir -- "$extensions_cinnamon/$menu_extension" 2>/dev/null || true
}

# Turn the extension off and delete its files. One that was not installed here, or that somebody
# has changed, stays with anything else in the folder.
remove_menu_extension() {
  [ -f "$state_menu" ] && owns_menu_extension || return 0
  [ "$(sum_menu_extension)" = "$(cat "$state_menu")" ] || return 0
  if command -v cinnamon >/dev/null 2>&1; then
    enabled=$(list_extensions remove) && [ -n "$enabled" ] &&
      gsettings set org.cinnamon enabled-extensions "$enabled" || return 1
  fi
  (cd "$extensions_cinnamon/$menu_extension" && rm -f -- extension.js metadata.json) || return 1
  (cd "$HOME/.config/blindtext" && rm -f -- cinnamon-menu)
  rmdir -- "$extensions_cinnamon/$menu_extension" 2>/dev/null || true
}
