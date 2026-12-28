# shellcheck shell=sh
# A record of the files that an installation leaves, one in each line after its sum. A file that is not in it,
# or that is not as it says, is of the user: it is neither replaced nor removed.

# Print the line of a file with these contents.
record_line() { # CONTENTS FILE
  recorded_sum=$(sha256sum <"$1") && printf '%s  %s\n' "${recorded_sum%% *}" "$2"
}

# Tell whether a file is as an installation left it: 1 says that it is not, and 2 that nobody can know.
is_recorded() { # RECORD FILE
  [ -e "$1" ] || return 1
  [ -r "$1" ] || return 2
  # a pipe in the place of a file would hold whoever reads it
  if [ -L "$2" ] || [ ! -f "$2" ]; then return 1; fi
  recorded_line=$(record_line "$2" "$2" 2>/dev/null) || return 2
  grep -qxF -- "$recorded_line" "$1"
}

# Give a file its place in one step, because a program may have the one before open. It is noted first, so
# that an installation that is cut knows it. One of the user stays.
offer_file() { # RECORD MODE SOURCE DESTINATION
  if [ -e "$4" ] || [ -L "$4" ]; then
    is_recorded "$1" "$4"
    case $? in 0) ;; 1) return 0 ;; *) return 1 ;; esac
  fi
  recorded_line=$(record_line "$3" "$4") || return 1
  printf '%s\n' "$recorded_line" >>"$1" || return 1
  [ -z "${recorded_new:-}" ] || printf '%s\n' "$recorded_line" >>"$recorded_new" || return 1
  recorded_copy=$(mktemp "$4.XXXXXX") || return 1
  if ! install -m "$2" -- "$3" "$recorded_copy" || ! mv -fT -- "$recorded_copy" "$4"; then
    rm -f -- "$recorded_copy"
    return 1
  fi
}

# Keep a copy of a file that is going to be replaced and that no installation left as it is. The path of its copy is
# in recorded_aside, which is empty if there was nothing to keep.
keep_changed() { # RECORD FILE
  recorded_aside=
  [ -e "$2" ] || [ -L "$2" ] || return 0
  is_recorded "$1" "$2"
  case $? in 0) return 0 ;; 1) ;; *) return 1 ;; esac
  recorded_aside=$(mktemp "$2.propio.XXXXXX") && cp -P -p --remove-destination -- "$2" "$recorded_aside"
}

# Remove what is as it was left, except what is also in KEPT. A file that cannot be known or removed fails, and
# then the record has to stay to try again.
remove_recorded() { # RECORD [KEPT]
  [ -e "$1" ] || return 0
  recorded_lines=$(cat -- "$1") || return 1
  recorded_status=0
  while read -r _ recorded_file; do
    [ -n "$recorded_file" ] || continue
    if [ -n "${2:-}" ] && cut -d ' ' -f 3- <"$2" | grep -qxF -- "$recorded_file"; then continue; fi
    is_recorded "$1" "$recorded_file"
    case $? in
      0) rm -f -- "$recorded_file" || recorded_status=1 ;;
      1) ;;
      *) recorded_status=1 ;;
    esac
  done <<LINES
$recorded_lines
LINES
  return "$recorded_status"
}
