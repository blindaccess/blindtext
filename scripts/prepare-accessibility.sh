#!/usr/bin/env bash
# prepares at-spi2-core 2.62.0 and orca 51.1 in an isolated user prefix. Download and install build
# dependencies with apt as root before running.
set -euo pipefail

if [ "${EUID:-$(id -u)}" -eq 0 ]; then
  echo "error: run this script as a normal user, not as root" >&2
  exit 1
fi

for reader_command in curl sha256sum tar meson ninja pkg-config python3 awk paste find flock; do
  if ! command -v "$reader_command" >/dev/null 2>&1; then
    echo "error: $reader_command is missing; install the dependencies with apt as root" >&2
    exit 1
  fi
done

python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' || {
  echo "error: orca 51 needs python 3.10 or later" >&2
  exit 1
}

pkg-config --atleast-version=2.62 glib-2.0 || {
  installed=$(pkg-config --modversion glib-2.0 2>/dev/null || echo "not available")
  echo "error: at-spi2-core 2.62.0 needs glib 2.62 or later; found $installed" >&2
  exit 1
}

name_prefix="$HOME/.local/opt/blindtext"
# A file, or a link that leads nowhere, is not of this script.
if { [ -e "$name_prefix" ] || [ -L "$name_prefix" ]; } && [ ! -d "$name_prefix" ]; then
  echo "error: $name_prefix is not a folder, so it is not touched" >&2
  exit 1
fi
temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-accesibilidad.XXXXXX")
# What was installed before, until both programs of this version are in its place.
previous=
finish() {
  status=$?
  if [ -n "$previous" ]; then
    rm -rf -- "$name_prefix"
    if [ -d "$previous/prefix" ] && ! mv -- "$previous/prefix" "$name_prefix"; then
      echo "error: what was installed is in $previous/prefix" >&2
    else
      rm -rf -- "$previous"
    fi
  fi
  rm -rf "$temporary"
  exit "$status"
}
trap finish EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

# network deadlines: without them a hung connection would leave the script waiting forever.
timeout_connection=15
timeout_total=600

download() {
  curl --fail --location --silent --show-error \
    --connect-timeout "$timeout_connection" --max-time "$timeout_total" "$1" --output "$2"
}

verify_download() {
  local object_name="$1"
  local url="$2"
  local sidecar_url="$3"
  local sidecar="$temporary/$object_name.sha256sum"
  local text_line

  download "$url" "$temporary/$object_name"
  download "$sidecar_url" "$sidecar"
  text_line=$(awk -v name="$object_name" '$2 == name || $2 == "*" name { print; found = 1; exit } END { if (!found) exit 1 }' "$sidecar") || {
    echo "error: the official sidecar has no sum for $object_name" >&2
    return 1
  }
  (
    cd "$temporary"
    printf '%s\n' "$text_line" | sha256sum --check --status || {
      echo "error: the official sum is not that of $object_name" >&2
      return 1
    }
  )
  tar -xf "$temporary/$object_name" -C "$temporary"
}

verify_download \
  "at-spi2-core-2.62.0.tar.xz" \
  "https://download.gnome.org/sources/at-spi2-core/2.62/at-spi2-core-2.62.0.tar.xz" \
  "https://download.gnome.org/sources/at-spi2-core/2.62/at-spi2-core-2.62.0.sha256sum"
verify_download \
  "orca-51.1.tar.xz" \
  "https://download.gnome.org/sources/orca/51/orca-51.1.tar.xz" \
  "https://download.gnome.org/sources/orca/51/orca-51.1.sha256sum"

mkdir -p "$(dirname -- "$name_prefix")"
# Another run for the same prefix waits, so that a failure never takes away what the other one installed.
exec 9<"$(dirname -- "$name_prefix")"
flock -x 9
copy=$(mktemp -d "$name_prefix.previous.XXXXXX")
if [ -d "$name_prefix" ]; then
  cp -a -- "$name_prefix" "$copy/prefix" || { rm -rf -- "$copy"; exit 1; }
else
  # without -p, whatever appeared there meanwhile stays
  mkdir -- "$name_prefix" || { rm -rf -- "$copy"; exit 1; }
fi
previous=$copy
meson setup "$temporary/build-atspi" "$temporary/at-spi2-core-2.62.0" \
  --prefix="$name_prefix" --libdir=lib --buildtype=release --wrap-mode=nodownload \
  -Dgtk2_atk_adaptor=false -Dsystemd_user_dir="$temporary/systemd-user"
meson compile -C "$temporary/build-atspi"
meson install -C "$temporary/build-atspi"

export PKG_CONFIG_PATH="$name_prefix/lib/pkgconfig:$name_prefix/share/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export GI_TYPELIB_PATH="$name_prefix/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}"
pythonpaths=$(find "$name_prefix/lib" -type d \
  \( -name site-packages -o -name dist-packages \) -print | paste -sd:)
if [ -n "$pythonpaths" ]; then
  export PYTHONPATH="$pythonpaths${PYTHONPATH:+:$PYTHONPATH}"
fi

meson setup "$temporary/build-orca" "$temporary/orca-51.1" \
  --prefix="$name_prefix" --libdir=lib --buildtype=release --wrap-mode=nodownload \
  -Dmathcat=false
meson compile -C "$temporary/build-orca"
meson install -C "$temporary/build-orca"
previous=
rm -rf -- "$copy"

echo "accessibility installed in: $name_prefix"
echo "versions: at-spi2-core 2.62.0, orca 51.1"
echo "the systemd service is only in the temporary directory, which is deleted on exit"
echo "run the tests with the isolated variables documented in docs/entorno/accesibilidad-upstream.md"
