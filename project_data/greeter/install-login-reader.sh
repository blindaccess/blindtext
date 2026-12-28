#!/bin/sh
# Enable or disable BlindText on the login screens of LightDM, greetd and SDDM.
#
# Usage: install-login-reader.sh enable [READER_BINARY] | disable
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
# Every file that this installer may create, the settings that use the others first.
sddm_files="$settings $wanted $unit $theme/Main.qml $theme/metadata.desktop $theme/theme.conf"
lightdm_files="$lightdm_settings $runtime/lightdm-greeter.sh"
reader_files="$runtime/login-reader.sh $runtime/blindtext"
files="$sddm_files $lightdm_files $reader_files"
# The list of the ones that it did create.
list=$runtime/installed-files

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

# Tell whether a file is in a list.
is_listed() { # FILE LIST
  printf '%s\n' "$2" | grep -qxF -- "$1"
}

# Remove the files that were installed here, and their list after them.
disable_reader() {
  installed=$(installed_files)
  for file in $files; do
    ! is_listed "$file" "$installed" || rm -f -- "$root$file"
  done
  rm -f -- "$root$list"
  remove_folders
}

# Remove the folders of this installer that have nothing else.
remove_folders() {
  for folder in "$root$theme" "$root$runtime"; do
    if [ -d "$folder" ]; then
      rmdir -- "$folder" 2>/dev/null || echo "This folder has other files and stays: $folder" >&2
    fi
  done
}

# Keep a copy of the installation that is there, which may be the one in use.
save_previous() {
  previous=$(mktemp -d)
  for file in $planned $list; do
    if is_there "$root$file"; then
      mkdir -p -- "$previous$(dirname -- "$file")"
      cp -P -p -- "$root$file" "$previous$file"
    fi
  done
}

# Undo a partial installation and put back the one that was there.
rollback() {
  status=$?
  trap - EXIT HUP INT TERM
  if [ "$status" -ne 0 ]; then
    for file in $planned $list; do
      rm -f -- "$root$file" || true
      if is_there "$previous$file"; then
        mkdir -p -- "$root$(dirname -- "$file")"
        cp -P -p -- "$previous$file" "$root$file"
      fi
    done
    remove_folders 2>/dev/null
    echo "Nothing was changed." >&2
  fi
  rm -rf -- "$previous"
  exit "$status"
}

# Install the reader, then point SDDM at the accessible form and LightDM at the reader, if they are there.
enable_reader() {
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
  save_previous
  trap rollback EXIT
  trap 'exit 143' HUP INT TERM
  install -d -m 755 "$root$runtime"
  install -m 755 "$binary" "$root$runtime/blindtext"
  install -m 755 "$directory/login-reader.sh" "$root$runtime/login-reader.sh"
  if [ -d "$root/usr/share/sddm" ]; then
    install -d -m 755 "$root$theme" "$root/etc/sddm.conf.d" "$root$(dirname -- "$wanted")"
    install -m 644 "$directory/sddm-theme/Main.qml" "$directory/sddm-theme/metadata.desktop" \
      "$directory/sddm-theme/theme.conf" "$root$theme/"
    install -m 644 "$directory/blindtext-login.service" "$root$unit"
    ln -sfn "$unit" "$root$wanted"
    install -m 644 "$directory/sddm.conf" "$root$settings"
    echo "SDDM will speak on its next login screen."
  fi
  if [ -d "$root/etc/lightdm" ]; then
    install -m 755 "$directory/lightdm-greeter.sh" "$root$runtime/lightdm-greeter.sh"
    install -d -m 755 "$root$(dirname -- "$lightdm_settings")"
    install -m 644 "$directory/lightdm.conf" "$root$lightdm_settings"
    echo "LightDM will speak on its next login screen."
  fi
  # what a previous version installed is still of this installer
  # shellcheck disable=SC2086 # one line for each file
  printf '%s\n' $planned $installed | sort -u >"$root$list"
  if [ -f "$root/etc/greetd/config.toml" ]; then
    echo "For greetd, put this before the greeter command in /etc/greetd/config.toml:"
    echo "  $runtime/login-reader.sh"
  fi
}

case "${1:-}" in
  enable) shift; enable_reader "$@" ;;
  disable) disable_reader ;;
  *) echo "Usage: $0 enable [READER_BINARY] | disable" >&2; exit 2 ;;
esac
