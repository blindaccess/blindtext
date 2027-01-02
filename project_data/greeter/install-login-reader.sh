#!/bin/sh
# Enable or disable BlindText on the login screens of LightDM, greetd and SDDM.
#
# Usage: install-login-reader.sh enable [READER_BINARY [ACCOUNT]] | disable [ACCOUNT | all]
#
# ACCOUNT is the number of a user whose package asks for it. What several accounts asked for stays until the
# last one leaves it, and what was enabled without an account stays until it is disabled in the same way.
# «disable all» takes it away for everybody.
set -eu
[ "$(id -u)" -eq 0 ] || { echo "Run this script with sudo." >&2; exit 2; }
directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# DESTDIR is the root of another tree, such as the one of the tests.
root=${DESTDIR:-}
runtime=/usr/local/libexec/blindtext-login
unit=/etc/systemd/user/blindtext-login.service
wanted=/etc/systemd/user/default.target.wants/blindtext-login.service
theme=/usr/share/sddm/themes/blindtext
settings=/etc/sddm.conf.d/90-blindtext.conf
lightdm_settings=/etc/lightdm/lightdm.conf.d/90-blindtext.conf
# The administrator writes the call to the reader here, and only the administrator takes it away.
greetd_settings=/etc/greetd/config.toml
# What makes a login screen use the other files.
entries="$settings $wanted $lightdm_settings"
# Every file that this installer may create, the entries first.
sddm_files="$settings $wanted $unit $theme/Main.qml $theme/metadata.desktop $theme/theme.conf"
lightdm_files="$lightdm_settings $runtime/lightdm-greeter.sh"
reader_files="$runtime/login-reader.sh $runtime/blindtext"
files="$sddm_files $lightdm_files $reader_files"
# The list of the ones that it did create, and who asked for them.
list=$runtime/installed-files
accounts=$runtime/accounts
# The folders that it created, which are the only ones that it removes.
noted=$runtime/created-folders

# The copy that is not in its place yet, with a name that nobody else has.
temporary=

# Serialize changes to the login screen.
exec 9>"$root/run/lock/blindtext-login.lock"
flock -x 9

# Tell whether something has the name of a file.
is_there() {
  [ -e "$1" ] || [ -L "$1" ]
}

# Print the files that were installed here. The installations from before have no list.
installed_files() {
  if [ -f "$root$list" ]; then
    cat -- "$root$list"
  elif [ -f "$root$runtime/blindtext" ]; then
    # shellcheck disable=SC2086 # one line for each file
    printf '%s\n' $reader_files
    # shellcheck disable=SC2086 # one line for each file
    [ ! -f "$root$unit" ] || printf '%s\n' $sddm_files
  fi
}

# Print the folders that an installation created. The ones from before have no note of them, so they are the ones of
# its files.
created_folders() { # INSTALLED_FILES
  if [ -f "$root$noted" ]; then
    cat -- "$root$noted"
    return
  fi
  for file in $1; do
    case $file in
      "$theme"/*) echo "$theme" ;;
      "$runtime"/*) echo "$runtime" ;;
    esac
  done | sort -u
}

# Tell whether a file is in a list. No program does it, so it cannot fail and look like a no: then a login screen
# would call a program that is gone.
is_listed() { # FILE LIST
  case "
$2
" in *"
$1
"*) return 0 ;; esac
  return 1
}

# Print what goes with each entry of this package, whether it is in the list or not. An older installation wrote
# its list at the end, so one that was cut has no list or a part of it.
# shellcheck disable=SC2086 # one line for each file
files_of_entries() { # LIST
  if is_listed "$lightdm_settings" "$1" || cmp -s "$directory/lightdm.conf" "$root$lightdm_settings"; then
    printf '%s\n' $lightdm_files $reader_files
  fi
  if is_listed "$settings" "$1" || cmp -s "$directory/sddm.conf" "$root$settings"; then
    printf '%s\n' $sddm_files $reader_files
  fi
}

# Tell which entry that nobody installed here still calls the programs, if there is one.
strange_entry() { # LIST
  for file in $entries; do
    is_listed "$file" "$1" && continue
    if grep -qsF -e "$runtime" -e "${theme##*/}" "$root$file"; then
      echo "$file"
      return
    fi
  done
}

# Tell whether greetd still opens its screen through the reader. What cannot be read counts as a yes.
greetd_uses_reader() {
  is_there "$root$greetd_settings" || return 1
  called=0
  greetd_lines=$(grep -v '^[[:space:]]*#' -- "$root$greetd_settings") || called=$?
  [ "$called" -le 1 ] || return 0
  case $greetd_lines in *"$runtime"*) return 0 ;; esac
  return 1
}

# Remove the files that were installed here, and their list after them. Everything is known before anything is
# removed, and what calls the programs goes away before them.
disable_reader() {
  installed=$(installed_files)
  if [ -n "$installed" ] && greetd_uses_reader; then
    echo "greetd opens its screen with the reader, so nothing is removed." >&2
    echo "Take $runtime/login-reader.sh out of the command in $greetd_settings and run this again." >&2
    return 1
  fi
  installed="$installed
$(files_of_entries "$installed")"
  strange=$(strange_entry "$installed")
  if [ -n "$strange" ]; then
    echo "This entry is not the one that was installed and still uses the reader, so nothing is removed: $strange" >&2
    return 1
  fi
  removed=
  for file in $files; do
    ! is_listed "$file" "$installed" || removed="$removed $file"
  done
  created=$(created_folders "$removed") || return 1
  for file in $removed; do
    rm -f -- "$root$file"
  done
  for file in $entries; do
    if is_listed "$file" "$installed" && is_there "$root$file"; then
      echo "This entry could not be removed, so its programs stay: $file" >&2
      return 1
    fi
  done
  rm -f -- "$root$accounts" "$root$list" "$root$noted"
  remove_folders
}

# Forget an account, and disable the reader if nobody else asked for it.
leave_account() { # ACCOUNT
  # the installations from before have no note of the accounts
  [ -e "$root$accounts" ] || { [ "$1" != computer ] || disable_reader; return 0; }
  # without knowing who asked for it, it stays as it is
  asked=$(cat -- "$root$accounts") || return 1
  if ! is_listed "$1" "$asked"; then
    echo "Nobody asked for it like this. To take it away for everybody: $0 disable all" >&2
    return 0
  fi
  filtered=0
  others=$(printf '%s\n' "$asked" | grep -vxF -- "$1") || filtered=$?
  [ "$filtered" -le 1 ] || return 1
  if [ -z "$others" ]; then
    disable_reader
    return 0
  fi
  replace_accounts "$others" || return 1
  echo "The login screen goes on speaking for the others who asked for it."
}

# Write the accounts through a copy of its own, where each one looks for its own number, and remove only that one if it fails.
replace_accounts() { # ACCOUNTS
  temporary=$(mktemp "$root$accounts.XXXXXX") || return 1
  if ! { printf '%s\n' "$1" >"$temporary" && chmod 644 "$temporary" &&
    mv -fT -- "$temporary" "$root$accounts"; }; then
    rm -f -- "$temporary"
    return 1
  fi
  temporary=
}

# Print who asks for the reader now. An installation without a note was made by hand, and an empty one was
# cut while it was written: the reader stays for whoever it was until somebody takes it away for everybody.
asking_accounts() { # ACCOUNT
  if [ -s "$root$accounts" ]; then
    cat -- "$root$accounts" || return 1
  elif [ -n "$installed" ]; then
    echo computer
  fi
  printf '%s\n' "$1"
}

# Remove the folders that were created here and have nothing else.
remove_folders() {
  for folder in $created; do
    if [ -d "$root$folder" ]; then
      rmdir -- "$root$folder" 2>/dev/null || echo "This folder has other files and stays: $root$folder" >&2
    fi
  done
}

# Keep a copy of the installation that is there, which may be the one in use.
save_previous() {
  previous=$(mktemp -d)
  for file in $planned $accounts $list $noted; do
    if is_there "$root$file"; then
      mkdir -p -- "$previous$(dirname -- "$file")"
      cp -P -p -- "$root$file" "$previous$file"
    fi
  done
}

# Leave a file as it was before, in one step.
put_back() { # FILE
  if ! is_there "$previous$1"; then
    rm -f -- "$root$1"
    return
  fi
  mkdir -p -- "$root$(dirname -- "$1")" && temporary=$(mktemp "$root$1.XXXXXX") &&
    cp -P -p --remove-destination -- "$previous$1" "$temporary" && mv -fT -- "$temporary" "$root$1" &&
    temporary=
}

# Put back everything. A login screen whose program is missing would let nobody in, so the entries go
# away first and only come back when the rest is whole.
restore_previous() {
  for file in $entries; do
    ! is_listed "$file" "$planned_lines" || rm -f -- "$root$file" || return 1
  done
  for file in $planned $accounts $list $noted; do
    is_listed "$file" "$entry_lines" || put_back "$file" || return 1
  done
  for file in $entries; do
    ! is_listed "$file" "$planned_lines" || put_back "$file" || return 1
  done
}

# Undo a partial installation and put back the one that was there.
rollback() {
  status=$?
  trap - EXIT
  trap '' HUP INT TERM
  set +e
  [ -z "$temporary" ] || rm -f -- "$temporary"
  if [ "$status" -ne 0 ]; then
    # shellcheck disable=SC2086 # one line for each file
    planned_lines=$(printf '%s\n' $planned)
    # shellcheck disable=SC2086 # one line for each file
    entry_lines=$(printf '%s\n' $entries)
    if ! restore_previous; then
      echo "The installation of before could not come back. The login screen works without speech." >&2
      echo "Its files are in $previous" >&2
      exit "$status"
    fi
    remove_folders 2>/dev/null
    echo "Nothing was changed." >&2
  fi
  rm -rf -- "$previous"
  exit "$status"
}

# Give a file its place in one step, because a login screen may start at any moment.
place() { # MODE SOURCE DESTINATION
  temporary=$(mktemp "$root$3.XXXXXX")
  install -m "$1" "$2" "$temporary"
  mv -fT -- "$temporary" "$root$3"
  temporary=
}

# Point SDDM at the accessible form.
enable_sddm() {
  install -d -m 755 "$root$theme" "$root/etc/sddm.conf.d" "$root$(dirname -- "$wanted")"
  for file in Main.qml metadata.desktop theme.conf; do
    place 644 "$directory/sddm-theme/$file" "$theme/$file"
  done
  place 644 "$directory/blindtext-login.service" "$unit"
  ln -sfn "$unit" "$root$wanted"
  place 644 "$directory/sddm.conf" "$settings"
  echo "SDDM will speak on its next login screen."
}

# Point LightDM at the reader.
enable_lightdm() {
  place 755 "$directory/lightdm-greeter.sh" "$runtime/lightdm-greeter.sh"
  install -d -m 755 "$root$(dirname -- "$lightdm_settings")"
  place 644 "$directory/lightdm.conf" "$lightdm_settings"
  echo "LightDM will speak on its next login screen."
}

# Install the reader, and then what each login screen that is there needs.
enable_reader() { # [READER_BINARY [ACCOUNT]]
  binary=${1:-$directory/../blindtext-generico}
  for source in "$binary" "$directory/login-reader.sh" "$directory/blindtext-login.service" \
    "$directory/sddm.conf" "$directory/sddm-theme/Main.qml" \
    "$directory/sddm-theme/metadata.desktop" "$directory/sddm-theme/theme.conf" \
    "$directory/lightdm-greeter.sh" "$directory/lightdm.conf"; do
    [ -f "$source" ] || { echo "Missing file: $source" >&2; return 1; }
  done
  planned=$reader_files
  [ ! -d "$root/etc/lightdm" ] || planned="$lightdm_files $planned"
  [ ! -d "$root/usr/share/sddm" ] || planned="$sddm_files $planned"
  installed=$(installed_files)
  for file in $planned; do
    if is_there "$root$file" && ! is_listed "$file" "$installed"; then
      echo "This file was not installed here, so it is not touched: $file" >&2
      return 1
    fi
  done
  # its own step, so that a failure never leaves an empty list
  if ! asking=$(asking_accounts "${2:-computer}") || ! asking=$(printf '%s\n' "$asking" | sort -u) ||
    [ -z "$asking" ]; then
    echo "The accounts that ask for the reader could not be listed. Nothing was changed." >&2
    return 1
  fi
  created=$(created_folders "$installed")
  for file in $planned; do
    folder=$(dirname -- "$file")
    case $folder in
      "$theme" | "$runtime") [ -d "$root$folder" ] || is_listed "$folder" "$created" || created="$created
$folder" ;;
    esac
  done
  save_previous
  trap rollback EXIT
  trap 'exit 143' HUP INT TERM
  install -d -m 755 "$root$runtime"
  # The whole list is there before anything uses it, so an installation that is cut can be removed.
  # What a previous version installed is still of this installer.
  # shellcheck disable=SC2086 # one line for each file
  printf '%s\n' $planned $installed | sort -u >"$previous/list"
  place 644 "$previous/list" "$list"
  # shellcheck disable=SC2086 # one line for each folder
  printf '%s\n' $created >"$previous/folders"
  place 644 "$previous/folders" "$noted"
  place 755 "$binary" "$runtime/blindtext"
  place 755 "$directory/login-reader.sh" "$runtime/login-reader.sh"
  [ ! -d "$root/usr/share/sddm" ] || enable_sddm
  [ ! -d "$root/etc/lightdm" ] || enable_lightdm
  # at once, because half a list would forget who needs the voice
  replace_accounts "$asking"
  if [ -f "$root$greetd_settings" ]; then
    echo "For greetd, put this before the greeter command in $greetd_settings:"
    echo "  $runtime/login-reader.sh"
    echo "Take it out of there before you disable the reader."
  fi
}

usage() {
  echo "Usage: $0 enable [READER_BINARY [ACCOUNT]] | disable [ACCOUNT | all]" >&2
  exit 2
}

case "${1:-}" in
  enable)
    case "${3:-0}" in *[!0-9]*) usage ;; esac
    shift
    enable_reader "$@"
    ;;
  disable)
    case "${2:-computer}" in
      all) disable_reader ;;
      computer) leave_account computer ;;
      *[!0-9]*) usage ;;
      *) leave_account "$2" ;;
    esac
    ;;
  *) usage ;;
esac
