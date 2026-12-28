#!/bin/sh
# Build the staged Debian 13 GNOME live image in this directory.
set -eu
cd -- "$(dirname -- "$0")"
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || {
  echo "Build the staged image on x86-64 Debian 13." >&2
  exit 2
}
# shellcheck source=/dev/null
. /etc/os-release
[ "${ID:-}:${VERSION_ID:-}" = debian:13 ] || exit 2
command -v lb >/dev/null 2>&1 || { echo "Install the Debian live-build package." >&2; exit 2; }

# Configure the standard live boot with its graphical auto-login session.
lb config --distribution trixie --architectures amd64 --binary-images iso-hybrid \
  --debian-installer none --archive-areas "main non-free-firmware" \
  --bootappend-live "boot=live components"
# A copied workspace may have lost its folder modes.
chmod -R go-w config
exec sudo lb build
