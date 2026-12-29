# shellcheck shell=sh
# A record of the files that an installation leaves, one in each line after its sum. A file that is not in it,
# or that is not as it says, is of the user: it is neither replaced nor removed.

# Tell whether a text is one of these lines. No program does it, so it cannot fail and look like a no.
is_line_of() { # TEXT LINES
  case "
$2
" in *"
$1
"*) return 0 ;; esac
  return 1
}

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
# then the record has to stay to try again. Without knowing what is kept nothing is removed.
remove_recorded() { # RECORD [KEPT]
  [ -e "$1" ] || return 0
  recorded_lines=$(cat -- "$1") || return 1
  recorded_kept=
  [ -z "${2:-}" ] || recorded_kept=$(cut -d ' ' -f 3- <"$2") || return 1
  recorded_status=0
  while read -r _ recorded_file; do
    [ -n "$recorded_file" ] || continue
    ! is_line_of "$recorded_file" "$recorded_kept" || continue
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

# The sums of every service and start of GNOME that was published before the installations had a record.
older_program="081427368a5eeb768af42761c9f4a818ebba05895af144dbc53deeb04339dfb2
196a8ea050df4ee68ef45f5efda4c1fd0fe6a047ea9f2f5806038963f4dfa8bd
1c54edd538fa6192401106246da0359f72500a8d08279a83b5a00f1216ca7959
1cbdfd97f8f267d03f8d27a29b5f56fd23cec34f00e2bc458ed9bf456b26af9e
94eb9dcb156aeb1f8acaba395bc8b79d70e1031fa328ffc255f213443421eabf
b70c121aae9c63c090a9521d8a62c39881fa8c3d2d4ce189ce8addbfafe9f6a8
bfeca48623b84dee77bc27d083d7fb5f99067e29a0e7163f5f5fe5c0ed765b39
46a55f58ac5c5899f5c62b423cec22cbbe523fcfa65b9f529dc40cb3910cd787
a57a5992b985581bac3ef3cf366f351032ab87ff57d68d05485ab4a76cef5c20"

# Start the record of an installation that left none. Its program is taken as it is, and the service and the
# start only if nobody has changed them.
adopt_program() { # RECORD PROGRAM SERVICE START
  : >"$1.new" || return 1
  for adopted in "$2" "$3" "$4"; do
    [ -f "$adopted" ] && [ ! -L "$adopted" ] || continue
    adopted_line=$(record_line "$adopted" "$adopted") || return 1
    [ "$adopted" = "$2" ] || is_line_of "${adopted_line%% *}" "$older_program" || continue
    printf '%s\n' "$adopted_line" >>"$1.new" || return 1
  done
  mv -f -- "$1.new" "$1"
}

# End the record of what was removed. What stays is of the user, and an empty record says so: without one, the
# next removal would take it for an installation from before.
end_record() { # RECORD FILE...
  ended_record=$1
  shift
  for ended in "$@"; do
    if [ -e "$ended" ] || [ -L "$ended" ]; then
      : >"$ended_record"
      return
    fi
  done
  rm -f -- "$ended_record"
}
