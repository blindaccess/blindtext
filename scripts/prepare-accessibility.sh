#!/usr/bin/env bash
# prepares at-spi2-core 2.62.0 and orca 51.1 in an isolated user prefix. Download and install build
# dependencies with apt as root before running.
set -euo pipefail

if [ "${EUID:-$(id -u)}" -eq 0 ]; then
  echo "error: ejecutá este script como usuario normal, no como root" >&2
  exit 1
fi

for reader_command in curl sha256sum tar meson ninja pkg-config python3 awk paste find; do
  if ! command -v "$reader_command" >/dev/null 2>&1; then
    echo "error: falta $reader_command; instalá las dependencias con apt como root" >&2
    exit 1
  fi
done

python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' || {
  echo "error: orca 51 requiere python 3.10 o posterior" >&2
  exit 1
}

pkg-config --atleast-version=2.62 glib-2.0 || {
  installed=$(pkg-config --modversion glib-2.0 2>/dev/null || echo "no disponible")
  echo "error: at-spi2-core 2.62.0 requiere glib 2.62 o posterior; se encontró $installed" >&2
  exit 1
}

name_prefix="$HOME/.local/opt/blindtext"
temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-accesibilidad.XXXXXX")
# What was installed before, until both programs of this version are in its place.
previous=
finish() {
  status=$?
  if [ -n "$previous" ]; then
    rm -rf -- "$name_prefix"
    if [ -d "$previous/prefix" ] && ! mv -- "$previous/prefix" "$name_prefix"; then
      echo "error: lo que estaba instalado quedó en $previous/prefix" >&2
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
  text_line=$(awk -v nombre="$object_name" '$2 == nombre || $2 == "*" nombre { print; encontrado = 1; exit } END { if (!encontrado) exit 1 }' "$sidecar") || {
    echo "error: el sidecar oficial no contiene una suma para $object_name" >&2
    return 1
  }
  (
    cd "$temporary"
    printf '%s\n' "$text_line" | sha256sum --check --status || {
      echo "error: la suma oficial no coincide para $object_name" >&2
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
copy=$(mktemp -d "$name_prefix.previous.XXXXXX")
if [ -d "$name_prefix" ]; then
  cp -a -- "$name_prefix" "$copy/prefix" || { rm -rf -- "$copy"; exit 1; }
fi
previous=$copy
mkdir -p "$name_prefix"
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

echo "accesibilidad instalada en: $name_prefix"
echo "versiones: at-spi2-core 2.62.0, orca 51.1"
echo "el servicio de systemd quedó solo en el directorio temporal y se eliminará al salir"
echo "lanzá las pruebas con las variables aisladas documentadas en docs/entorno/accesibilidad-upstream.md"
