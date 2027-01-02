#!/bin/sh
# Installs blindtext in the user's account: binary, session service and startup.
#
# uso: ./instalar.sh
#
# Check the distribution and install missing runtime dependencies.
# Install the executable and start the user's screen reader service.
#
# The messages are short phrases, one per line, to be heard with a screen reader. There are no
# tables, progress bars or colors.

set -u

say() {
  printf '%s\n' "$*"
}

directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
binary="$directory/blindtext"
unit="$directory/blindtext.service"
destination_binary="$HOME/.local/bin/blindtext"
destination_unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/blindtext.service"
# Resolve the user's GNOME autostart entry.
autostart="$directory/blindtext-autostart.desktop"
destination_autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/blindtext-autostart.desktop"
state_orca="$HOME/.config/blindtext/orca-antes"
state_toolkit="$HOME/.config/blindtext/toolkit-antes"
# The program, its service and its start, as this installer leaves them.
record_program="$HOME/.config/blindtext/program-files"
. "$directory/orca-sesion.sh" || exit 2
. "$directory/recorded-files.sh" || exit 2
# shellcheck source=../plasma/plasma-session.sh
. "$directory/plasma-session.sh" || exit 2
. "$directory/package-platform.sh" || exit 2
. "$directory/package-dependencies.sh" || exit 2
. "$directory/sound-server.sh" || exit 2
. "$directory/own-keyboard.sh" || exit 2
. "$directory/session-autostart.sh" || exit 2
. "$directory/thunar-view.sh" || exit 2
. "$directory/cinnamon-menu.sh" || exit 2
. "$directory/voices.sh" || exit 2
. "$directory/login-voice.sh" || exit 2

# The session manager may be in the login's XDG_RUNTIME_DIR and not in this shell's.
administrator() {
  if XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" systemctl --user "$@" 2>/dev/null; then
    return 0
  fi
  XDG_RUNTIME_DIR="/run/user/$(id -u)" systemctl --user "$@"
}

say "Instalando blindtext."
say "Comprobando el sistema."

if [ "$(id -u)" -eq 0 ]; then
  say "Corré el instalador con tu usuario habitual, sin sudo."
  exit 1
fi

# shellcheck source=/dev/null
. /etc/os-release 2>/dev/null || true
# Reject a package built for a different distribution before writing files.
package_target=$(cat "$directory/package-release.txt" 2>/dev/null) || package_target=unknown
if ! local_release=$(package_release) || ! package_fits "$package_target" "$local_release"; then
  say "Este paquete es para $package_target."
  say "Este sistema es ${PRETTY_NAME:-desconocido}."
  say "No sigo, para no romper nada."
  exit 1
fi
select_package_dependencies || exit 2

if ! command -v gnome-shell >/dev/null 2>&1 && ! has_plasma && ! needs_own_keyboard; then
  say "No encuentro GNOME, Plasma, Cinnamon ni Xfce en este sistema."
  say "El lector necesita GNOME 48, Plasma 6.3, Cinnamon 6.4 o Xfce 4.20, o más nuevos."
  say "No sigo."
  exit 1
fi

supports_x86_64_v3() {
  option_flags=$(grep -m 1 '^flags' /proc/cpuinfo 2>/dev/null) || return 1
  for option_flag in avx avx2 bmi1 bmi2 f16c fma abm movbe xsave; do
    case " $option_flags " in
      *" $option_flag "*) ;;
      *) return 1 ;;
    esac
  done
  return 0
}

if ! supports_x86_64_v3; then
  binary="$directory/blindtext-generico"
  say "Este procesador no tiene AVX2."
  say "Instalo la versión para procesadores más viejos."
  say "La voz Daniela puede no alcanzar a hablar en este equipo."
fi

if [ ! -x "$binary" ]; then
  say "Falta el programa blindtext en esta carpeta."
  say "Volvé a descomprimir el paquete completo."
  exit 1
fi

# Two sound servers fight for the card, so the one that the reader needs takes the place of the other.
if ! offer_pipewire; then
  say "No instalé blindtext."
  exit 1
fi

# Check the dependencies before changing any user files.
say "Mirando qué paquetes de $distribution faltan."
# shellcheck disable=SC2086 # the list is split by words on purpose
missing=$(missing_packages $requirements $optional)

if [ -n "$missing" ]; then
  say "Faltan estos paquetes de $distribution:$missing"
  say "Los instalo con $package_manager."
  say "Puede pedirte tu contraseña."
  # shellcheck disable=SC2086 # the list is split by words on purpose
  if ! install_runtime_packages $missing; then
    # shellcheck disable=SC2086 # the list is split by words on purpose
    if [ -n "$(missing_packages $requirements)" ]; then
      say "No se pudieron instalar los paquetes."
      say "Fijate si hay red y volvé a correr ./instalar.sh."
      exit 1
    fi
    say "Sigo sin $optional: la voz Daniela no va a alcanzar las velocidades más altas."
  fi
else
  say "No falta ningún paquete de $distribution."
fi

# Cinnamon and Xfce do not give the keys to a reader, so this user gets the access that the reader needs.
access_added=0
undo_access() {
  [ "$access_added" -eq 0 ] || undo_own_keyboard || say "No pude quitar el permiso del teclado."
}
if needs_own_keyboard && ! has_own_keyboard; then
  say "Tu escritorio no le pasa las teclas a los lectores."
  say "Agrego tu usuario al grupo blindtext, que puede leer el teclado."
  say "Puede pedirte tu contraseña."
  if ! prepare_own_keyboard "$directory/90-blindtext-input.rules"; then
    say "No pude dar permiso para el teclado. No instalé nada."
    exit 1
  fi
  # an installation that does not end takes it back
  access_added=1
  trap undo_access EXIT
fi

# The process of the reader, if it runs.
reader_process() {
  administrator show -p MainPID --value blindtext.service 2>/dev/null
}

# Tell whether something has a name, also a link that leads nowhere.
is_there() {
  [ -e "$1" ] || [ -L "$1" ]
}

# Keep the version that works until the new one speaks.
was_active=$(administrator is-active blindtext.service 2>/dev/null)
previous_process=$(reader_process)
# There was a reader if both its program and its service could be used: a link that leads nowhere is not one.
had_reader=0
{ [ ! -f "$destination_unit" ] || [ ! -f "$destination_binary" ] || [ ! -x "$destination_binary" ]; } || had_reader=1
saved=$(mktemp -d) || exit 1
trap 'undo_access; rm -rf -- "$saved"' EXIT
for installed in "$destination_binary" "$destination_unit" "$destination_autostart"; do
  ! is_there "$installed" || cp -P -p -- "$installed" "$saved/" || exit 1
done

# In a first installation there is nothing of the package yet.
start_record() {
  [ ! -e "$record_program" ] || return 0
  if [ -f "$state_orca" ]; then
    adopt_program "$record_program" "$destination_binary" "$destination_unit" "$destination_autostart"
  else
    : >"$record_program"
  fi
}

say "Guardando cómo estaba Orca."
mkdir -p "$HOME/.config/blindtext" && start_record || exit 1
if [ ! -f "$state_orca" ]; then
  previous=$(gsettings get org.gnome.desktop.a11y.applications screen-reader-enabled 2>/dev/null) || previous=desconocido
  # A note cut in the middle would be taken for another one.
  if ! printf '%s\n' "$previous" >"$state_orca.new" || ! mv -f -- "$state_orca.new" "$state_orca"; then
    rm -f -- "$state_orca.new"
    exit 1
  fi
fi

# Cinnamon has a switch of its own. An installation from before did not note it.
if has_cinnamon && [ ! -f "$state_cinnamon" ]; then
  reader_before=
  [ "$was_active" = active ] ||
    reader_before=$(gsettings get org.cinnamon.desktop.a11y.applications screen-reader-enabled 2>/dev/null)
  printf '%s\n' "${reader_before:-desconocido}" >"$state_cinnamon" || exit 1
fi

say "Ahora preparo blindtext como lector de tu cuenta."
say "Para recuperar voz desde el escritorio, apretá Alt+F2, escribí orca --replace y apretá Enter."
say "Para cerrar blindtext: Insert+Q."
say "Para ver qué dice el servicio: journalctl --user -u blindtext -n 40."
say "Para desinstalar: ./desinstalar.sh en esta carpeta."
say "Cuando termines de escuchar esto, apretá Enter para seguir."
# The user is waited for: each one listens at their own pace, and Orca can read slower or faster.
read -r _ || true

say "Preparando el autoarranque del lector solo para esta cuenta."
if ! hide_autostart_orca; then
  say "No pude preparar el autoarranque de Orca. Tu lector sigue disponible."
  exit 1
fi
orca_was_active=0
! orca_active || orca_was_active=1
if ! change_reader_gnome true; then
  say "No pude activar los eventos de accesibilidad de GNOME."
  # The version that was installed goes on, and two readers would speak at once.
  [ "$was_active" = active ] || recover_orca
  exit 1
fi
note_woken_orca "$orca_was_active"

# Plasma launches the reader from its own accessibility switch.
if ! install_plasma_switch "$directory"; then
  say "No pude preparar el interruptor de lector de pantalla de Plasma; sigo igual."
fi

# The menu of Cinnamon tells nothing about a program that was already visited.
if ! install_menu_extension "$directory/blindtext-menu@blindtext"; then
  say "No pude preparar el menú de Cinnamon; sigo igual."
fi

# Some browsers and toolkits also need the applications' accessibility.
if [ ! -f "$state_toolkit" ]; then
  gsettings get org.gnome.desktop.interface toolkit-accessibility 2>/dev/null >"$state_toolkit" \
    || printf 'desconocido\n' >"$state_toolkit"
fi
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null \
  || say "No pude encender la accesibilidad de las aplicaciones; sigo igual."

# VS Code and its open versions only expose their tree with these two options.
if command -v python3 >/dev/null 2>&1; then
  python3 -I "$directory/vscode-accessibility.py" enable \
    || say "No pude preparar VS Code para el lector; sigo igual."
fi

# The reader starts with these libraries already in their place.
install_voice_support "$directory/voices" ||
  say "No pude preparar la carpeta de voces. El lector habla igual con eSpeak."

service_healthy() {
  [ "$(administrator is-active blindtext.service 2>/dev/null)" = active ] &&
    [ "$(administrator show -p NRestarts --value blindtext.service 2>/dev/null)" = 0 ]
}

start_service() {
  administrator daemon-reload || return 1
  administrator reset-failed blindtext.service >/dev/null 2>&1 || true
  # Remove the unconditional start link left by earlier installations.
  administrator disable blindtext.service >/dev/null 2>&1 || return 1
  administrator restart blindtext.service >/dev/null 2>&1 || return 1
  wait_period=0
  until service_healthy; do
    [ "$wait_period" -lt 20 ] || return 1
    sleep 0.5
    wait_period=$((wait_period + 1))
  done
  sleep 3
  service_healthy
}

# Give a file its place. It is noted before, so that an installation that is cut knows it, and one that the user
# made or changed keeps a copy.
place_file() { # MODE SOURCE DESTINATION
  keep_changed "$record_program" "$3" || return 1
  [ -z "$recorded_aside" ] || printf '%s\n' "$recorded_aside" >>"$saved/copies" || return 1
  printf '%s\n' "$3" >>"$saved/placed" || return 1
  record_line "$2" "$3" >>"$record_program" && install -m "$1" "$2" "$3"
}

# Say where the files of the user are, or remove their copies because the files themselves are back.
end_copies() { # said | removed
  [ -f "$saved/copies" ] || return 0
  while read -r copy_kept; do
    if [ "$1" = removed ]; then
      rm -f -- "$copy_kept"
    else
      say "En ese lugar había un archivo que no dejó este instalador. Lo guardé en $copy_kept."
    fi
  done <"$saved/copies"
}

# Leave in the record only the files as they are now.
note_program() {
  : >"$record_program.new" || return 1
  for installed in "$destination_binary" "$destination_unit" "$destination_autostart"; do
    record_line "$installed" "$installed" >>"$record_program.new" || return 1
  done
  mv -f -- "$record_program.new" "$record_program"
}

# Hand future activations to GNOME after confirming that speech can start.
install_autostart() {
  mkdir -p "$(dirname -- "$destination_autostart")" &&
    place_file 644 "$autostart" "$destination_autostart"
}

# Replace the program and its service.
copy_program() {
  mkdir -p "$HOME/.local/bin" "$(dirname -- "$destination_unit")" &&
    place_file 755 "$binary" "$destination_binary" &&
    place_file 644 "$unit" "$destination_unit"
}

# Put back the files that this run replaced, and take away the ones that were not there. The program may be
# running, so it is not written over.
restore_files() {
  [ -f "$saved/placed" ] || return 0
  while read -r installed; do
    put_back "$installed" "$saved/${installed##*/}" || return 1
  done <"$saved/placed"
}

put_back() { # FILE COPY
  if ! is_there "$2"; then
    rm -f -- "$1"
    return
  fi
  returning=$(mktemp "$1.XXXXXX") || return 1
  if ! cp -P -p --remove-destination -- "$2" "$returning" || ! mv -fT -- "$returning" "$1"; then
    rm -f -- "$returning"
    return 1
  fi
}

# Leave the account as it was, in a first installation that failed. Another reader speaks by now.
undo_first_installation() {
  administrator disable --now blindtext.service >/dev/null 2>&1
  if restore_files; then
    end_copies removed
    if undo_account_changes; then
      say "No quedó instalado nada. Tus archivos están como antes."
    else
      say "Algunos ajustes de tu cuenta quedaron cambiados. Para devolverlos, corré ./desinstalar.sh."
    fi
  else
    end_copies said
    say "El servicio quedó apagado, pero no pude quitar todos los archivos. Corré ./desinstalar.sh."
  fi
  administrator daemon-reload >/dev/null 2>&1 || true
}

# Take back what the preparation changed besides the program. With a version from before, it is still hers.
undo_account_changes() {
  ! is_there "$saved/${destination_binary##*/}" || return 0
  undone=0
  remove_plasma_switch || undone=1
  remove_menu_extension "$directory/blindtext-menu@blindtext" || undone=1
  remove_voice_support || undone=1
  restore_application_access "$state_toolkit" || undone=1
  restore_editor_access "$directory" || undone=1
  return "$undone"
}

# Tell whether the version that was working speaks. It may never have stopped.
previous_speaks() {
  [ "$was_active" = active ] || return 1
  start_service && return 0
  [ "${previous_process:-0}" != 0 ] && [ "$(reader_process)" = "$previous_process" ]
}

# Leave the new version running, or say what failed.
install_version() {
  switch_sound_server || { say "No pude pasar el sonido a PipeWire. Reiniciá y corré ./instalar.sh."; return 1; }
  say "Copiando el programa."
  copy_program || { say "No pude copiar el programa."; return 1; }
  start_service || { say "blindtext no arrancó."; return 1; }
  install_autostart || { say "No pude preparar el arranque de blindtext."; return 1; }
}

if ! install_version; then
  restored=0
  if ! is_there "$saved/${destination_binary##*/}"; then
    : # without a version before, the new one stays until another reader speaks
  elif restore_files; then
    restored=1
    end_copies removed
  else
    # What could not go back is the only copy of the version before.
    trap undo_access EXIT
    say "No pude volver a poner la versión anterior. Quedó guardada en $saved."
  fi
  if [ "$restored" -eq 1 ] && previous_speaks; then
    say "Volví a la versión que tenías, y está funcionando."
    say "Para ver qué falló: journalctl --user -u blindtext -n 40."
    exit 1
  fi
  # A reader that the user had closed stays closed, and it comes back in the next session as before. Without
  # its service there was no reader, and what came back is something else of the user.
  if [ "$restored" -eq 1 ] && [ "$was_active" != active ] && [ "$had_reader" -eq 1 ]; then
    administrator stop blindtext.service >/dev/null 2>&1
    administrator daemon-reload >/dev/null 2>&1 || true
    say "Volví a la versión que tenías, que estaba cerrada. Va a arrancar cuando vuelvas a entrar."
    start_orca || say "Para tener voz ahora, apretá Alt+F2, escribí orca --replace y apretá Enter."
    say "Para ver qué falló: journalctl --user -u blindtext -n 40."
    exit 1
  fi
  say "Vuelvo a encender Orca para que no te quedes sin voz."
  if recover_orca; then
    say "Orca está en marcha de nuevo. Si no lo oís, apretá Alt+F2, escribí orca --replace y apretá Enter."
  elif [ "$(administrator is-active blindtext.service 2>/dev/null)" = active ]; then
    # Nobody else speaks, so what is left of the reader stays, whatever its files are.
    hide_autostart_orca || true
    say "Orca no arrancó. Dejo encendido el blindtext que tenías."
    end_copies said
    exit 1
  else
    say "Orca no arrancó. Apretá Alt+F2, escribí orca --replace y apretá Enter."
  fi
  say "Para ver qué falló: journalctl --user -u blindtext -n 40."
  undo_first_installation
  exit 1
fi

access_added=0
# the longer record of before also has them
note_program || rm -f -- "$record_program.new"
end_copies said
# Make a running Plasma session use the new launcher.
administrator try-restart plasma-kaccess.service >/dev/null 2>&1 || true

close_new_orca
# Xfce has no switch for a reader, and Plasma may be installed later.
starts_alone=1
if ! install_session_start "$directory"; then
  starts_alone=0
  say "No pude preparar el arranque en Xfce, o hay otro archivo tuyo en su lugar. Sigo igual."
fi
show_thunar_list || say "No pude cambiar la vista de Thunar. Con Control+2 dice los archivos."
say "blindtext arrancó y el servicio quedó andando."
if needs_login_voice; then
  say "Preparo la voz para la pantalla donde se pone la clave al prender la computadora."
  say "Puede pedirte tu contraseña."
  install_login_voice "$directory" "$binary" ||
    say "No pude preparar esa pantalla. Sigue como estaba."
fi
say "Listo. blindtext quedó instalado."
if orca_active; then
  say "Orca sigue leyendo en esta sesión. Blindtext tomará el teclado al volver a entrar."
fi
# The group of the keyboard is only taken by a new start.
if needs_own_keyboard && { [ "$starts_alone" -eq 1 ] || has_cinnamon; }; then
  say "Para terminar, reiniciá la computadora. Al entrar te va a hablar blindtext."
elif needs_own_keyboard; then
  say "Para terminar, reiniciá la computadora. En Xfce blindtext no va a arrancar solo."
  say "Para arrancarlo: systemctl --user start blindtext."
fi
if [ -d "$voice_folder" ]; then
  say "Para agregar otra voz, dejá su archivo en la carpeta BlindText de tu carpeta personal."
  say "Para pasar de una voz a otra: Insert+0."
fi
