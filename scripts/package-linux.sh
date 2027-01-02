#!/bin/sh
# Build the BlindText archive for the current supported x86_64 release.
#
# Usage: scripts/package-linux.sh [--salida DIR] [--sin-compilar] [--voces DIR | --sin-voces]
#
# The build uses the VM lock and runs at low priority.
# The archive is DIR/blindtext-VERSION-RELEASE-x86_64.tar.gz.
# It includes both executables, the user service, installers and manuals.
# The unpacked files remain next to the archive for inspection.
# DIR defaults to ~/paquetes.
#
# --voces names the folder that scripts/prepare-voice-libraries.sh makes, by default ~/voice-libraries.
#
# Build on the target distribution so the executables use its system libraries.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
output_result="$HOME/paquetes"
compile_sources=1
voice_support="$HOME/voice-libraries"
# Only a folder that this script creates is deleted, never one of the environment.
package_scratch=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --sin-compilar) compile_sources=0; shift ;;
    --voces) voice_support=$2; shift 2 ;;
    --sin-voces) voice_support=; shift ;;
    --ayuda | -h) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
architecture=$(uname -m)
[ "$architecture" = x86_64 ] || {
  echo "error: the package is for x86_64; this system is $architecture" >&2
  exit 2
}
# shellcheck source=/dev/null
. /etc/os-release 2>/dev/null || true
. "$root/project_data/debian/package-platform.sh" || exit 2
. "$root/scripts/lib/publish_package.sh" || exit 2
. "$root/scripts/lib/voice_files.sh" || exit 2
release=$(package_release) || {
  echo "error: packaging supports Debian 13, Ubuntu 26.04, Fedora 45 and Arch Linux." >&2
  exit 2
}

voice_sums=
[ ! -f "$voice_support/$voice_list" ] || voice_sums=$(cat -- "$voice_support/$voice_list" 2>/dev/null)
if [ -n "$voice_support" ] && ! check_voice_files "$voice_support" "$voice_sums"; then
  echo "error: $voice_support is missing or not complete; make it with scripts/prepare-voice-libraries.sh or use --sin-voces" >&2
  exit 2
fi

version=$(cat "$root/VERSION") || exit 2
object_name="blindtext-$version-$release-$architecture"
destination="$output_result/$object_name"

binary="$root/target/release/blindtext"
binary_generic="$root/target/generico/release/blindtext"

# Build both variants in a private target and clean them under the same lock.
if [ "$compile_sources" -eq 1 ]; then
  package_scratch=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-package.XXXXXXXX") || exit 1
  trap 'rm -rf -- "$package_scratch"' EXIT
  trap 'exit 143' HUP INT TERM
  echo "building both release versions under the lock of the VM"
  (cd "$root" && flock -o "$HOME/verificar.cerrojo" nice -n 19 ionice -c 3 \
    sh -eus -- "$package_scratch" <<'BUILD'
package_scratch=$1
package_target="$package_scratch/target"

# Check that cargo clean removed both isolated build trees.
clean_package_targets() {
  build_status=$?
  trap - EXIT
  cargo clean --target-dir "$package_target" || exit 1
  if [ -e "$package_target" ]; then
    du -sh "$package_target" >&2
    exit 1
  fi
  printf '%s\n' "cargo clean removed the package build targets."
  exit "$build_status"
}
trap clean_package_targets EXIT
trap 'exit 143' HUP INT TERM

# Copy the release executables out before cleaning Cargo's targets.
cargo build --release -p startup_layer --bin blindtext --locked --target-dir "$package_target"
RUSTFLAGS="-C target-cpu=x86-64" cargo build --release -p startup_layer --bin blindtext \
  --locked --target-dir "$package_target/generico"
install -m 755 "$package_target/release/blindtext" "$package_scratch/blindtext"
install -m 755 "$package_target/generico/release/blindtext" "$package_scratch/blindtext-generico"
BUILD
  ) || {
    echo "error: the build failed" >&2
    exit 1
  }
  binary="$package_scratch/blindtext"
  binary_generic="$package_scratch/blindtext-generico"
fi

[ -f "$binary" ] && [ -x "$binary" ] || { echo "error: the program $binary is missing" >&2; exit 2; }
[ -f "$binary_generic" ] && [ -x "$binary_generic" ] || { echo "error: the program $binary_generic is missing" >&2; exit 2; }

# Everything is prepared apart, so a failure leaves the package that was there.
mkdir -p "$output_result" || exit 1
finished=$destination
staging=$(mktemp -d "$output_result/.package.XXXXXX") || exit 1
trap 'discard_staging "$staging"; rm -rf -- ${package_scratch:+"$package_scratch"}' EXIT
destination="$staging/$object_name"
mkdir -p "$destination" || exit 1
install -m 755 "$binary" "$destination/blindtext" || exit 1
install -m 755 "$binary_generic" "$destination/blindtext-generico" || exit 1
install -m 644 "$root/project_data/systemd/blindtext.service" "$destination/blindtext.service" || exit 1
# Include GNOME's screen reader autostart entry.
install -m 644 "$root/project_data/autostart/blindtext-autostart.desktop" "$destination/blindtext-autostart.desktop" || exit 1
install -m 644 "$root/project_data/autostart/blindtext-session.desktop" "$destination/blindtext-session.desktop" || exit 1
install -m 755 "$root/project_data/debian/session-start.sh" "$destination/session-start.sh" || exit 1
install -m 644 "$root/project_data/debian/thunar-view.sh" "$destination/thunar-view.sh" || exit 1
install -m 644 "$root/project_data/debian/session-autostart.sh" "$destination/session-autostart.sh" || exit 1
install -m 755 "$root/project_data/debian/instalar.sh" "$destination/instalar.sh" || exit 1
install -m 755 "$root/project_data/debian/desinstalar.sh" "$destination/desinstalar.sh" || exit 1
install -m 644 "$root/project_data/debian/package-platform.sh" "$destination/package-platform.sh" || exit 1
install -m 644 "$root/project_data/debian/package-dependencies.sh" "$destination/package-dependencies.sh" || exit 1
install -m 644 "$root/project_data/debian/sound-server.sh" "$destination/sound-server.sh" || exit 1
install -m 644 "$root/project_data/debian/own-keyboard.sh" "$destination/own-keyboard.sh" || exit 1
install -m 644 "$root/project_data/debian/cinnamon-menu.sh" "$destination/cinnamon-menu.sh" || exit 1
install -d "$destination/blindtext-menu@blindtext" || exit 1
for file_item in extension.js metadata.json; do
  install -m 644 "$root/project_data/cinnamon/blindtext-menu@blindtext/$file_item" \
    "$destination/blindtext-menu@blindtext/" || exit 1
done
install -m 644 "$root/recursos/udev/90-blindtext-input.rules" "$destination/90-blindtext-input.rules" || exit 1
printf '%s\n' "$release" > "$destination/package-release.txt" || exit 1
install -m 644 "$root/project_data/debian/orca-sesion.sh" "$destination/orca-sesion.sh" || exit 1
# Include the launcher for the screen reader switch of Plasma.
install -m 755 "$root/project_data/plasma/orca" "$destination/plasma-orca" || exit 1
install -m 644 "$root/project_data/plasma/plasma-kaccess.conf" "$destination/plasma-kaccess.conf" || exit 1
install -m 644 "$root/project_data/plasma/plasma-session.sh" "$destination/plasma-session.sh" || exit 1
install -m 755 "$root/project_data/debian/vscode-accessibility.py" "$destination/vscode-accessibility.py" || exit 1
install -m 644 "$root/project_data/debian/recorded-files.sh" "$destination/recorded-files.sh" || exit 1
install -m 644 "$root/project_data/debian/voices.sh" "$destination/voices.sh" || exit 1
install -m 644 "$root/project_data/debian/login-voice.sh" "$destination/login-voice.sh" || exit 1
if [ -n "$voice_support" ]; then
  # the build takes minutes, and what is published has to be what was checked before it
  if ! copy_voice_files "$voice_support" "$voice_sums" "$destination/voices" ||
    ! check_voice_files "$destination/voices" "$voice_sums"; then
    echo "error: the files of $voice_support changed while the package was being made" >&2
    exit 1
  fi
  install -m 644 "$root/project_data/debian/voces-LEEME.txt" "$destination/voices/LEEME.txt" || exit 1
fi
# Include the optional system greeter installation for Debian GDM.
if [ "$release" = debian13 ]; then
  install -m 755 "$root/project_data/debian/install-greeter.sh" "$destination/install-greeter.sh" || exit 1
  install -m 755 "$root/project_data/live/greeter-start.sh" "$destination/greeter-start.sh" || exit 1
  install -m 644 "$root/project_data/live/blindtext-greeter.desktop" "$destination/blindtext-greeter.desktop" || exit 1
fi
# Include the speaking login screens for LightDM, greetd and SDDM.
login_files="$destination/login-screens"
mkdir -p "$login_files/sddm-theme" || exit 1
for login_file in install-login-reader.sh lightdm-greeter.sh login-reader.sh; do
  install -m 755 "$root/project_data/greeter/$login_file" "$login_files/$login_file" || exit 1
done
for login_file in blindtext-login.service lightdm.conf sddm.conf sddm-theme/Main.qml \
  sddm-theme/metadata.desktop sddm-theme/theme.conf; do
  install -m 644 "$root/project_data/greeter/$login_file" "$login_files/$login_file" || exit 1
done
install -m 644 "$root/project_data/debian/LEEME.txt" "$destination/LEEME.txt" || exit 1
install -m 644 "$root/project_data/debian/README.txt" "$destination/README.txt" || exit 1
install -m 644 "$root/project_data/debian/SHORTCUTS.txt" "$destination/SHORTCUTS.txt" || exit 1

tar -czf "$destination.tar.gz" -C "$staging" "$object_name" || {
  echo "error: the tar could not be made" >&2
  exit 1
}
publish_package "$staging" "$object_name" "$output_result" || exit 1
echo "done: $finished.tar.gz"
echo "size: $(du -h "$finished.tar.gz" | cut -f1)"
