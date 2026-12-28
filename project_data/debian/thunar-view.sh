# shellcheck shell=sh
# The view of Thunar, the files of Xfce. Its icons and its compact list tell nothing to a reader, and
# the list with details does.
note_thunar="$HOME/.config/blindtext/thunar-before"
view_told=ThunarDetailsView

# Read a setting of Thunar. One that nobody has changed gives nothing.
read_thunar() { # SETTING
  xfconf-query -c thunar -p "$1" 2>/dev/null
}

write_thunar() { # SETTING VALUE
  xfconf-query -c thunar -p "$1" -n -t string -s "$2" >/dev/null 2>&1
}

# Open the folders as a list, and note how they were. A second installation keeps the first note.
show_thunar_list() {
  command -v thunar >/dev/null 2>&1 && command -v xfconf-query >/dev/null 2>&1 || return 0
  if [ ! -f "$note_thunar" ]; then
    mkdir -p "$(dirname -- "$note_thunar")" &&
      printf '%s\n%s\n' "$(read_thunar /last-view)" "$(read_thunar /default-view)" >"$note_thunar.new" &&
      mv -f -- "$note_thunar.new" "$note_thunar" || return 1
  fi
  write_thunar /last-view "$view_told" || return 1
  # without a fixed view Thunar opens the last one
  case $(read_thunar /default-view) in '' | void) ;; *) write_thunar /default-view "$view_told" ;; esac
}

# Give the folders their view back, unless the user has chosen another one since then.
restore_thunar_view() {
  [ -f "$note_thunar" ] || return 0
  if command -v xfconf-query >/dev/null 2>&1; then
    restore_thunar_setting /last-view "$(sed -n 1p "$note_thunar")" &&
      restore_thunar_setting /default-view "$(sed -n 2p "$note_thunar")" || return 1
  fi
  rm -f -- "$note_thunar"
}

restore_thunar_setting() { # SETTING BEFORE
  [ "$(read_thunar "$1")" = "$view_told" ] || return 0
  if [ -n "$2" ]; then
    write_thunar "$1" "$2"
  else
    xfconf-query -c thunar -p "$1" -r >/dev/null 2>&1
  fi
}
