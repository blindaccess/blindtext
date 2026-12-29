# shellcheck shell=sh
# The view of Thunar, the files of Xfce. Its icons and its compact list tell nothing to a reader, and
# the list with details does.
note_thunar="$HOME/.config/blindtext/thunar-before"
view_told=ThunarDetailsView

# Read a setting of Thunar. One that nobody has changed gives nothing, and it fails if nobody can know.
read_thunar() { # SETTING
  xfconf-query -c thunar -p "$1" 2>/dev/null && return 0
  case $(LC_ALL=C xfconf-query -c thunar -p "$1" 2>&1) in *"does not exist"*) return 0 ;; esac
  return 1
}

write_thunar() { # SETTING VALUE
  xfconf-query -c thunar -p "$1" -n -t string -s "$2" >/dev/null 2>&1
}

# Open the folders as a list, and note how they were. A second installation keeps the first note.
show_thunar_list() {
  command -v thunar >/dev/null 2>&1 && command -v xfconf-query >/dev/null 2>&1 || return 0
  if [ ! -f "$note_thunar" ]; then
    last_thunar=$(read_thunar /last-view) && default_thunar=$(read_thunar /default-view) &&
      mkdir -p "$(dirname -- "$note_thunar")" &&
      printf '%s\n%s\n' "$last_thunar" "$default_thunar" >"$note_thunar.new" &&
      mv -f -- "$note_thunar.new" "$note_thunar" || return 1
  fi
  write_thunar /last-view "$view_told" || return 1
  # without a fixed view Thunar opens the last one
  default_thunar=$(read_thunar /default-view) || return 1
  case $default_thunar in '' | void | "$view_told") return 0 ;; esac
  note_fixed_default "$default_thunar" && write_thunar /default-view "$view_told"
}

# A default that the user fixed after the first installation is noted before it is changed.
note_fixed_default() { # VIEW
  noted_default=$(sed -n 2p "$note_thunar") || return 1
  case $noted_default in '' | void) ;; *) return 0 ;; esac
  noted_last=$(sed -n 1p "$note_thunar") &&
    printf '%s\n%s\n' "$noted_last" "$1" >"$note_thunar.new" &&
    mv -f -- "$note_thunar.new" "$note_thunar"
}

# Give the folders their view back, unless the user has chosen another one since then.
restore_thunar_view() {
  [ -f "$note_thunar" ] || return 0
  # without Xfce there is nothing to change, and the note stays in case it comes back
  command -v xfconf-query >/dev/null 2>&1 || return 0
  # a note that cannot be read is not one of views that were never chosen
  last_thunar=$(sed -n 1p "$note_thunar") && default_thunar=$(sed -n 2p "$note_thunar") &&
    restore_thunar_setting /last-view "$last_thunar" || return 1
  # a default that was not fixed was never changed, so what it says now is of the user
  case $default_thunar in
    '' | void) ;;
    *) restore_thunar_setting /default-view "$default_thunar" || return 1 ;;
  esac
  rm -f -- "$note_thunar"
}

restore_thunar_setting() { # SETTING BEFORE
  now_thunar=$(read_thunar "$1") || return 1
  [ "$now_thunar" = "$view_told" ] || return 0
  if [ -n "$2" ]; then
    write_thunar "$1" "$2"
  else
    xfconf-query -c thunar -p "$1" -r >/dev/null 2>&1
  fi
}
