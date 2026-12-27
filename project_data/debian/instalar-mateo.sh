#!/bin/sh
set -eu

say() {
  printf '%s\n' "$*"
}

version=1.18.5
revision=6929324d2f0486dc889aebe4e0a630d9ea30b143
blindtext="$HOME/.local/bin/blindtext"
base="$HOME/.local/opt"
name_prefix="$base/blindtext-rhvoice-$version"
unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/blindtext.service.d"
setting="$unit/40-blindtext-mateo.conf"

if [ "$(id -u)" -eq 0 ] || [ ! -x "$blindtext" ]; then
  say "Primero instalá BlindText. Corré este instalador con tu usuario habitual."
  exit 1
fi

prepared_item() {
  [ -f "$1/lib/libRHVoice.so.5" ] &&
    [ -f "$1/share/RHVoice/languages/Spanish/language.info" ] &&
    [ -f "$1/share/RHVoice/voices/Mateo/voice.info" ]
}

# Download a component group and check every pinned submodule.
download_component() {
  component_path=$1
  component_name=$2
  say "RHVoice: $component_name."
  timeout 300 git -c color.ui=never -c advice.detachedHead=false -C "$source_tree" \
    submodule update --quiet --init --depth 1 --jobs 4 -- "$component_path"
  component_status=$(git -C "$source_tree" submodule status -- "$component_path")
  if [ -z "$component_status" ] || printf '%s\n' "$component_status" | grep -qv '^ '; then
    say "RHVoice: $component_name revision mismatch."
    return 1
  fi
  say "RHVoice: $component_name verified."
}

if ! prepared_item "$name_prefix"; then
  for program in git c++ pkg-config scons; do
    if ! command -v "$program" >/dev/null 2>&1; then
      say "Faltan herramientas para instalar Mateo."
      say "Corré sudo apt install build-essential git pkg-config scons y volvé a intentarlo."
      exit 1
    fi
  done
  mkdir -p -- "$base"
  temporary=$(mktemp -d "$base/.blindtext-mateo.XXXXXXXX")
  trap 'rm -rf -- "$temporary"' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  say "Descargando RHVoice $version y los datos de español y Mateo."
  # Verify the root revision before downloading its pinned components.
  source_tree="$temporary/origen"
  timeout 180 git -c color.ui=never -c advice.detachedHead=false \
    clone --quiet --depth 1 --branch "$version" https://github.com/RHVoice/RHVoice.git "$source_tree"
  if [ "$(git -C "$source_tree" rev-parse HEAD)" != "$revision" ]; then
    say "La revisión descargada de RHVoice no coincide con la esperada."
    exit 1
  fi
  download_component external/libs/boost Boost
  download_component src/third-party/cldr CLDR
  download_component data/languages/Spanish Spanish
  download_component data/voices/Mateo Mateo
  say "Preparando RHVoice para este equipo. BlindText sigue disponible durante la instalación."
  (cd "$source_tree" && timeout 1800 nice -n 10 scons -j2 \
    prefix="$name_prefix" DESTDIR="$temporary/archivos" languages=spanish audio_libs=none install)
  origin_state="$temporary/archivos$name_prefix"
  if ! prepared_item "$origin_state"; then
    say "La instalación quedó incompleta. Se conserva la voz anterior."
    exit 1
  fi
  if ! mv -T -- "$origin_state" "$name_prefix"; then
    say "Ya hay archivos en $name_prefix. Se conserva la voz anterior."
    exit 1
  fi
fi

# Keep the voice of now until Mateo speaks.
preferences="${XDG_CONFIG_HOME:-$HOME/.config}/blindtext/config.toml"
saved=$(mktemp -d)
trap 'rm -rf -- "$saved" ${temporary:+"$temporary"}' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
for kept in "$preferences" "$setting"; do
  [ ! -f "$kept" ] || cp -p -- "$kept" "$saved/"
done

# Put back the voice of before, writing through a link that leads to the preferences.
restore_voice() {
  for kept in "$preferences" "$setting"; do
    if [ -f "$saved/${kept##*/}" ]; then cp -- "$saved/${kept##*/}" "$kept"; else rm -f -- "$kept"; fi
  done
  systemctl --user daemon-reload
}

# Start the reader again and tell whether it stays.
restart_reader() {
  systemctl --user reset-failed blindtext.service 2>/dev/null || true
  systemctl --user restart blindtext.service && sleep 3 &&
    systemctl --user is-active --quiet blindtext.service
}

mkdir -p -- "$unit"
temporary_setting=$(mktemp "$setting.XXXXXXXX")
if ! printf '%s\n' \
  '[Service]' \
  "Environment=\"BLINDTEXT_RHVOICE_DATOS=%h/.local/opt/blindtext-rhvoice-$version/share/RHVoice\"" \
  "Environment=\"LD_LIBRARY_PATH=%h/.local/opt/blindtext-rhvoice-$version/lib\"" \
  >"$temporary_setting" || ! mv -fT -- "$temporary_setting" "$setting"; then
  rm -f -- "$temporary_setting"
  say "No se pudo guardar la configuración de Mateo."
  exit 1
fi

was_active=0
! systemctl --user is-active --quiet blindtext.service || was_active=1
if ! systemctl --user daemon-reload || ! "$blindtext" config poner voz rhvoice; then
  restore_voice || true
  say "No se pudo elegir a Mateo. Se conserva la voz anterior."
  exit 1
fi
if [ "$was_active" -eq 1 ] && ! restart_reader; then
  say "El lector no quedó andando con Mateo. Vuelvo a la voz anterior."
  restore_voice || say "No se pudo devolver toda la configuración anterior."
  if restart_reader; then
    say "El lector volvió a hablar con la voz anterior."
  else
    say "El lector no arrancó. Apretá Alt+F2, escribí orca --replace y apretá Enter."
  fi
  exit 1
fi
say "Mateo quedó seleccionado. Si RHVoice no puede hablar, BlindText avisa y usa eSpeak."
