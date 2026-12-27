#!/bin/sh
# Enable or disable BlindText on greetd and SDDM login screens.
#
# Usage: install-login-reader.sh enable [READER_BINARY] | disable
set -eu
[ "$(id -u)" -eq 0 ] || { echo "Run this script with sudo." >&2; exit 2; }
directory=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
# DESTDIR is the root of another tree, such as the one of the tests.
root=${DESTDIR:-}
runtime=/usr/local/libexec/blindtext-login
unit=/etc/systemd/user/blindtext-login.service
wanted=/etc/systemd/user/default.target.wants/blindtext-login.service
theme=/usr/share/sddm/themes/blindtext
settings=/etc/sddm.conf.d/90-blindtext.conf
# Every file that this installer creates, the settings that use the others first.
files="$settings $wanted $unit $theme/Main.qml $theme/metadata.desktop $theme/theme.conf
$runtime/login-reader.sh $runtime/blindtext"

# Serialize changes to the login screen.
exec 9>"$root/run/lock/blindtext-login.lock"
flock -x 9

# Remove only the files this installer creates.
disable_reader() {
  for file in $files; do
    rm -f -- "$root$file"
  done
  for folder in "$root$theme" "$root$runtime"; do
    if [ -d "$folder" ]; then
      rmdir -- "$folder"
    fi
  done
}

# Keep a copy of the installation that is there, which may be the one in use.
save_previous() {
  previous=$(mktemp -d)
  for file in $files; do
    if [ -e "$root$file" ] || [ -L "$root$file" ]; then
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
    disable_reader || true
    for file in $files; do
      if [ -e "$previous$file" ] || [ -L "$previous$file" ]; then
        mkdir -p -- "$root$(dirname -- "$file")"
        cp -P -p -- "$previous$file" "$root$file"
      fi
    done
    echo "Nothing was changed." >&2
  fi
  rm -rf -- "$previous"
  exit "$status"
}

# Install the reader, then point SDDM at the accessible form when present.
enable_reader() {
  binary=${1:-$directory/../blindtext-generico}
  for source in "$binary" "$directory/login-reader.sh" "$directory/blindtext-login.service" \
    "$directory/sddm.conf" "$directory/sddm-theme/Main.qml" \
    "$directory/sddm-theme/metadata.desktop" "$directory/sddm-theme/theme.conf"; do
    [ -f "$source" ] || { echo "Missing file: $source" >&2; return 1; }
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
