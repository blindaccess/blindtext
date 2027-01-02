# shellcheck shell=sh
# Tell whether a name is taken, also by a link that leads nowhere.
is_taken() {
  [ -e "$1" ] || [ -L "$1" ]
}

# Put a finished package in the place of the one before, or leave that one as it was.
# STAGING is a folder of OUTPUT with the unpacked files and their archive, both called NAME.
publish_package() { # STAGING NAME OUTPUT
  # A move to a folder would leave the archive inside it.
  if [ -d "$3/$2.tar.gz" ]; then
    echo "error: $3/$2.tar.gz is a folder; the package was not published" >&2
    return 1
  fi
  # Two publications at once would mix the folder of one with the archive of the other.
  if ! command -v flock >/dev/null 2>&1; then
    echo "error: flock is missing; without it two publications could mix, so nothing was published" >&2
    return 1
  fi
  exec 9<"$3" && flock 9 || return 1
  package_is_intact=1
  if is_taken "$3/$2"; then
    is_unpacked_archive "$1" "$2" "$3" || package_is_intact=0
  fi
  # A signal between the folder and its archive would leave two versions, so it waits until both are there.
  trap '' HUP INT TERM
  replace_package "$1" "$2" "$3"
  published=$?
  trap 'exit 143' HUP INT TERM
  return "$published"
}

# Change the folder and its archive, or leave both as they were.
replace_package() { # STAGING NAME OUTPUT
  if is_taken "$3/$2"; then
    mv -T -- "$3/$2" "$1/previous" || {
      echo "error: the package could not be published; the previous one stays" >&2
      return 1
    }
  fi
  if mv -T -- "$1/$2" "$3/$2"; then
    # The new archive takes the name of the old one in a single step.
    if mv -fT -- "$1/$2.tar.gz" "$3/$2.tar.gz"; then
      if [ "$package_is_intact" -eq 1 ]; then
        rm -rf -- "$1/previous"
      else
        keep_changed_folder "$1/previous" "$3/$2.changed"
      fi
      return 0
    fi
    mv -T -- "$3/$2" "$1/$2"
  fi
  # What could not be taken away again is not mixed with the package from before.
  if is_taken "$3/$2"; then
    echo "error: the package could not be published; the new one has no archive" >&2
  elif ! is_taken "$1/previous" || mv -T -- "$1/previous" "$3/$2"; then
    echo "error: the package could not be published; the previous one stays" >&2
  else
    echo "error: the package could not be published" >&2
  fi
  return 1
}

# Print the kind, the permissions and the name of everything in a folder.
kinds_of() { # FOLDER
  (cd -- "$1" && find . -printf '%y %m %p\n' | sort)
}

# Tell whether the folder that is there is only what its archive has.
is_unpacked_archive() { # STAGING NAME OUTPUT
  [ -f "$3/$2.tar.gz" ] || return 1
  mkdir "$1/check" || return 1
  tar -xzpf "$3/$2.tar.gz" -C "$1/check" 2>/dev/null && diff -r --no-dereference -- "$1/check/$2" "$3/$2" \
    >/dev/null 2>&1 && kinds_of "$1/check/$2" >"$1/kinds" && kinds_of "$3/$2" | cmp -s - "$1/kinds"
  is_same=$?
  rm -rf -- "$1/check" "$1/kinds"
  return "$is_same"
}

# Somebody changed that folder, so it stays with a name of its own.
keep_changed_folder() { # FOLDER PLACE
  number=1
  while is_taken "$2.$number"; do number=$((number + 1)); done
  mv -- "$1" "$2.$number" && echo "notice: the previous folder had changes; it is in $2.$number" >&2
}

# Remove what was prepared, unless it has the only copy of the package that was there.
discard_staging() { # STAGING
  if is_taken "$1/previous"; then
    echo "error: the previous package is in $1/previous" >&2
  else
    rm -rf -- "$1"
  fi
}
