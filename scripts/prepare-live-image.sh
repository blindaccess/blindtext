#!/bin/sh
# Stage a speaking GNOME live image using an unpacked Debian reader archive.
set -eu
[ "$#" -eq 2 ] || { echo "Usage: $0 PACKAGE_DIRECTORY NEW_BUILD_DIRECTORY" >&2; exit 2; }
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
package=$(CDPATH='' cd -- "$1" && pwd)
[ "$package" -ef "$1" ] || { echo "The name of the package directory has a newline at its end." >&2; exit 2; }
destination=$2
live_files="$root/project_data/live"

# Require a portable Debian executable and its matching user service.
[ "$(cat "$package/package-release.txt")" = debian13 ] || exit 2
[ -f "$package/blindtext-generico" ] && [ -x "$package/blindtext-generico" ] || exit 2
[ -f "$package/blindtext.service" ] || exit 2
[ "$(grep -c '^ExecStart=' "$package/blindtext.service")" -eq 1 ] || exit 2
grep -q '^ExecStart=%h/\.local/bin/blindtext ' "$package/blindtext.service" || exit 2

# Keep the image folders closed to group writes, or the reader distrusts the desktop.
umask 022

# The shell takes the last newlines out of a name, and it would be the one of another folder.
newline='
'
case "$destination" in
  *"$newline"*) echo "The name of the build directory has a newline." >&2; exit 2 ;;
esac

# Everything is prepared apart, so a failure leaves the name free for the next attempt.
[ ! -e "$destination" ] && [ ! -L "$destination" ] || { echo "Already there: $destination" >&2; exit 1; }
parent=$(CDPATH='' cd -- "$(dirname -- "$destination")" && pwd)
[ "$parent" -ef "$(dirname -- "$destination")" ] || { echo "The folder of the build has a newline at its end." >&2; exit 2; }
finished="$parent/$(basename -- "$destination")"
staging=$(mktemp -d "$parent/.live-image.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT
trap 'exit 143' HUP INT TERM
destination="$staging/image"
mkdir -- "$destination"
config="$destination/config"
image_root="$config/includes.chroot"
autostart="$image_root/etc/skel/.config/autostart"
service_directory="$image_root/usr/lib/systemd/user"
mkdir -p "$config/package-lists" "$config/hooks/normal" "$autostart" \
  "$image_root/usr/local/bin" "$service_directory/blindtext.service.d" \
  "$image_root/usr/share/glib-2.0/schemas" "$image_root/usr/share/gdm/greeter/autostart"

# Reuse the Debian runtime dependencies and include a minimal GNOME desktop.
ID=debian
. "$root/project_data/debian/package-dependencies.sh"
select_package_dependencies
# shellcheck disable=SC2086 # one line for each package
printf '%s\n' linux-image-amd64 live-boot live-config live-config-systemd systemd-sysv \
  gnome-core gdm3 pipewire-audio orca speech-dispatcher speech-dispatcher-espeak-ng espeak-ng $requirements $optional \
  > "$config/package-lists/blindtext.list.chroot"

# Put the generic binary in the image and retain the archive's service policy.
install -m 755 "$package/blindtext-generico" "$image_root/usr/local/bin/blindtext"
sed 's|^ExecStart=%h/\.local/bin/blindtext |ExecStart=/usr/local/bin/blindtext |' \
  "$package/blindtext.service" > "$service_directory/blindtext.service"
install -m 644 "$live_files/startup-limits.conf" "$service_directory/blindtext.service.d/startup-limits.conf"
install -m 755 "$live_files/reader-start.sh" "$image_root/usr/local/bin/blindtext-live-start"
install -m 644 "$live_files/blindtext-live.desktop" "$autostart/blindtext-autostart.desktop"

# Use GDM's own session bus for the reader before login.
install -m 755 "$live_files/greeter-start.sh" "$image_root/usr/local/bin/blindtext-greeter-start"
install -m 644 "$live_files/blindtext-greeter.desktop" \
  "$image_root/usr/share/gdm/greeter/autostart/orca-autostart.desktop"

# Suppress duplicate readers only in the new live user's skeleton.
. "$root/project_data/debian/orca-sesion.sh"
input_blindtext > "$autostart/orca-autostart.desktop"
install -m 644 "$live_files/reader-settings.gschema.override" \
  "$image_root/usr/share/glib-2.0/schemas/99-blindtext-live.gschema.override"
install -m 755 "$live_files/compile-reader-settings.hook.chroot" \
  "$config/hooks/normal/0100-blindtext-settings.hook.chroot"
install -m 755 "$live_files/build-live-image.sh" "$destination/build-live-image.sh"
# In one step: it fails, and replaces nothing, if somebody took the name in between.
python3 -I "$root/scripts/lib/publish_directory.py" "$destination" "$finished"
printf '%s\n' "Live image configuration prepared in $finished" \
  "Run its build-live-image.sh on Debian 13 to produce the ISO."
