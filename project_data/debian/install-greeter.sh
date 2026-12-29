#!/bin/sh
# Enable or disable BlindText in Debian GDM with a reversible diversion.
set -eu

# Say why nothing was changed.
refuse() { echo "$1" >&2; exit 2; }
explain() { echo "$1" >&2; }

[ "$#" -eq 1 ] || refuse "Uso: install-greeter.sh enable | disable"
[ "$(id -u)" -eq 0 ] || refuse "Hace falta permiso de administrador: corré el instalador con sudo."
# DESTDIR is the root of another tree, such as the one of the tests.
root=${DESTDIR:-}
# shellcheck source=/dev/null
. "$root/etc/os-release"
[ "$ID" = debian ] && [ "$VERSION_ID" = 13 ] ||
  refuse "La pantalla de ingreso hablada se instala solo en Debian 13."
directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
entry=$root/usr/share/gdm/greeter/autostart/orca-autostart.desktop
backup=$entry.blindtext-distrib
runtime=$root/usr/local/libexec/blindtext-greeter
# One more file of the settings that Debian compiles for the login screen.
switch=$root/usr/share/gdm/dconf/95-blindtext

# Serialize changes to the system greeter.
exec 9>"$root/run/lock/blindtext-greeter.lock"
flock -x 9
# What this run leaves of the setting, for a failure to take it back.
temporary_switch=
switched=0
# An installation that is already there is whole.
committed=1

# Make the login screen read its settings again. Without this program it does it when it starts.
apply_settings() {
  [ -n "$root" ] || [ ! -x /usr/share/gdm/generate-config ] || /usr/share/gdm/generate-config ||
    explain "No pude aplicar el ajuste ahora: vale desde el próximo arranque."
}

# The setting that turns on the reader of the login screen, which Debian leaves off.
print_switch() {
  printf '[org/gnome/desktop/a11y/applications]\nscreen-reader-enabled=true\n'
}

# Tell whether the setting that is there is the one of this installer.
owns_switch() {
  [ -f "$switch" ] && [ ! -L "$switch" ] && print_switch | cmp -s - "$switch"
}

# Turn on the reader of the login screen. A setting of the administrator in its place stays.
turn_on_reader() {
  if [ -e "$switch" ] || [ -L "$switch" ]; then
    if ! owns_switch; then
      explain "Este ajuste no es el mío y no lo toco: $switch"
    elif [ ! -e "$runtime/switch-created" ] && [ "$committed" -eq 0 ]; then
      # it was there before the first installation, so it stays after the last one
      : >"$runtime/switch-found"
    fi
    return 0
  fi
  mkdir -p -- "$(dirname -- "$switch")"
  temporary_switch=$(mktemp "$switch.XXXXXXXX")
  print_switch >"$temporary_switch"
  chmod 644 "$temporary_switch"
  switched=1
  mv -T -- "$temporary_switch" "$switch"
  temporary_switch=
  : >"$runtime/switch-created"
  rm -f -- "$runtime/switch-found"
  apply_settings
}

# Leave the switch of the login screen as Debian has it. One that somebody has changed, that was there before, or
# that nobody knows who made, stays.
turn_off_reader() {
  [ ! -e "$runtime/switch-found" ] || return 0
  if ! owns_switch; then
    [ ! -e "$switch" ] || explain "Este ajuste cambió después de instalarlo y no lo toco: $switch"
    return 0
  fi
  if [ ! -e "$runtime/switch-created" ]; then
    explain "No sé si este ajuste estaba antes de instalar, así que lo dejo: $switch"
    return 0
  fi
  rm -f -- "$switch"
  apply_settings
}

# Identify the Debian diversion owned by this installer.
has_diversion() {
  [ "$(dpkg-divert --truename "$entry")" = "$backup" ] &&
    [ "$(dpkg-divert --listpackage "$entry")" = LOCAL ] &&
    [ -f "$backup" ] && [ ! -L "$backup" ]
}

# Verify the active entry against the installed copy.
owns_entry() {
  has_diversion &&
    [ ! -L "$entry" ] && cmp -s "$entry" "$runtime/greeter.desktop"
}

# Remove only the runtime files belonging to this installation.
remove_runtime() {
  rm -f -- "$runtime/blindtext" "$runtime/greeter-start.sh" "$runtime/greeter.desktop" \
    "$runtime/switch-created" "$runtime/switch-found"
  rmdir -- "$runtime"
}

# Restore Orca if initial installation fails after diverting its entry.
rollback_enable() {
  status=$?
  trap - EXIT HUP INT TERM
  if [ "$committed" -eq 0 ]; then
    [ -z "$temporary_switch" ] || rm -f -- "$temporary_switch"
    [ "$switched" -eq 0 ] || ! owns_switch || rm -f -- "$switch"
    if [ "$(dpkg-divert --truename "$entry")" = "$backup" ]; then
      if cmp -s "$entry" "$runtime/greeter.desktop"; then
        rm -f -- "$entry"
      fi
      dpkg-divert --local --rename --remove --divert "$backup" "$entry" || exit 1
    fi
    if [ -n "$temporary_entry" ]; then
      rm -f -- "$temporary_entry"
    fi
    if [ "$published" -eq 1 ]; then
      remove_runtime
    else
      rm -rf -- "$stage"
    fi
  fi
  exit "$status"
}

# Tell whether the installed files are the ones of this package.
is_this_version() {
  cmp -s "$directory/blindtext-generico" "$runtime/blindtext" &&
    cmp -s "$directory/greeter-start.sh" "$runtime/greeter-start.sh" &&
    sed "s|^Exec=/usr/local/bin/blindtext-greeter-start$|Exec=$runtime/greeter-start.sh|" \
      "$directory/blindtext-greeter.desktop" | cmp -s - "$runtime/greeter.desktop"
}

# Say what prevents the first installation, if anything does.
check_entry() {
  if [ ! -f "$entry" ] || [ -L "$entry" ]; then
    explain "Falta la entrada de Orca de la pantalla de ingreso, o es un enlace: $entry"
  elif [ -e "$backup" ] || [ -L "$backup" ]; then
    explain "Quedó una copia de otra instalación y no la toco: $backup"
  elif [ -e "$runtime" ] || [ -L "$runtime" ]; then
    explain "Ya existe esta carpeta y no la toco: $runtime"
  elif [ "$(dpkg-divert --truename "$entry")" != "$entry" ]; then
    explain "Otro programa ya reemplaza la entrada de Orca: $entry"
  else
    return 0
  fi
  return 1
}

# Stage the runtime and atomically replace the greeter's packaged entry.
enable_greeter() {
  if owns_entry; then
    if is_this_version; then
      turn_on_reader
      return
    fi
    explain "Ya hay otra versión instalada. Quitala primero con: sudo ./install-greeter.sh disable"
    return 1
  fi
  if [ "$(cat "$directory/package-release.txt")" != debian13 ]; then
    explain "Este paquete no es el de Debian 13."
    return 2
  fi
  check_entry || return 1

  mkdir -p -- "$(dirname -- "$runtime")"
  stage=$(mktemp -d "$runtime.XXXXXXXX")
  temporary_entry=
  committed=0
  published=0
  trap rollback_enable EXIT
  trap 'exit 143' HUP INT TERM
  temporary_entry=$(mktemp "$entry.XXXXXXXX")

  install -m 755 "$directory/blindtext-generico" "$stage/blindtext"
  install -m 755 "$directory/greeter-start.sh" "$stage/greeter-start.sh"
  sed "s|^Exec=/usr/local/bin/blindtext-greeter-start$|Exec=$runtime/greeter-start.sh|" \
    "$directory/blindtext-greeter.desktop" > "$stage/greeter.desktop"
  if [ "$(grep -c '^Exec=' "$stage/greeter.desktop")" -ne 1 ] ||
    ! grep -Fxq "Exec=$runtime/greeter-start.sh" "$stage/greeter.desktop"; then
    explain "La entrada del paquete no dice cómo arrancar el lector: volvé a descomprimirlo."
    return 1
  fi
  install -m 644 "$stage/greeter.desktop" "$temporary_entry"
  chmod 755 "$stage"
  mv -T -- "$stage" "$runtime"
  published=1
  dpkg-divert --local --rename --add --divert "$backup" "$entry"
  mv -T -- "$temporary_entry" "$entry"
  turn_on_reader
  committed=1
}

# Give the login screen its reader back if the entry of Orca did not return.
rollback_disable() {
  status=$?
  trap - EXIT HUP INT TERM
  if [ ! -e "$entry" ] && [ ! -L "$entry" ] && [ -f "$runtime/greeter.desktop" ]; then
    install -m 644 "$runtime/greeter.desktop" "$entry"
  fi
  exit "$status"
}

# Remove only the entry installed by this script and restore Orca.
disable_greeter() {
  if [ "$(dpkg-divert --truename "$entry")" = "$entry" ]; then
    if [ ! -e "$runtime" ]; then
      return 0
    fi
    if [ ! -f "$entry" ] || [ -L "$runtime" ] ||
      ! grep -Fxq "Exec=$runtime/greeter-start.sh" "$runtime/greeter.desktop"; then
      explain "Los archivos de esta carpeta no son los que instalé y no los toco: $runtime"
      return 1
    fi
    turn_off_reader
    remove_runtime
    return
  fi
  if ! has_diversion || [ ! -f "$runtime/greeter.desktop" ]; then
    explain "Otro programa reemplaza la entrada de Orca, o falta parte de mi instalación: $entry"
    return 1
  fi
  if [ -e "$entry" ] || [ -L "$entry" ]; then
    if ! owns_entry; then
      explain "La entrada cambió después de instalarla y no la toco: $entry"
      return 1
    fi
    trap rollback_disable EXIT
    trap 'exit 143' HUP INT TERM
    rm -- "$entry"
  fi
  if ! dpkg-divert --local --rename --remove --divert "$backup" "$entry"; then
    explain "No pude devolver la entrada de Orca, así que la pantalla de ingreso sigue con blindtext."
    return 1
  fi
  turn_off_reader
  remove_runtime
}

case "$1" in
  enable) enable_greeter ;;
  disable) disable_greeter ;;
  *) refuse "Uso: install-greeter.sh enable | disable" ;;
esac
