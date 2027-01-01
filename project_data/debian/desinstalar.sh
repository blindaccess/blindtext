#!/bin/sh
# Uninstalls blindtext from the user's account and returns Orca as it was.
#
# uso: ./desinstalar.sh [--forzar]
#
# Stops and removes the systemd --user service, removes the binary from ~/.local/bin and restores
# the value of screen-reader-enabled that the installer saved in ~/.config/blindtext/orca-antes. It
# does not delete the preferences in ~/.config/blindtext/config.toml.
#
# If Orca was reading before installing, Orca comes back first and only then blindtext is removed:
# if it cannot come back, nothing is uninstalled. With --forzar it uninstalls anyway.

set -u

say() {
  printf '%s\n' "$*"
}

destination_binary="$HOME/.local/bin/blindtext"
destination_unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/blindtext.service"
destination_autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/blindtext-autostart.desktop"
state_orca="$HOME/.config/blindtext/orca-antes"
state_toolkit="$HOME/.config/blindtext/toolkit-antes"
record_program="$HOME/.config/blindtext/program-files"
directory=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory/orca-sesion.sh" || exit 2
. "$directory/recorded-files.sh" || exit 2
# shellcheck source=../plasma/plasma-session.sh
. "$directory/plasma-session.sh" || exit 2
. "$directory/own-keyboard.sh" || exit 2
. "$directory/session-autostart.sh" || exit 2
. "$directory/thunar-view.sh" || exit 2
. "$directory/cinnamon-menu.sh" || exit 2
. "$directory/voices.sh" || exit 2
. "$directory/login-voice.sh" || exit 2

if [ "$(id -u)" -eq 0 ]; then
  say "Corré el desinstalador con tu usuario habitual, sin sudo."
  exit 1
fi

force=0
case "${1:-}" in
  '') ;;
  --forzar) force=1 ;;
  *) say "Uso: ./desinstalar.sh [--forzar]"; exit 2 ;;
esac

# The session manager may be in the login's XDG_RUNTIME_DIR and not in this shell's.
administrator() {
  if XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" systemctl --user "$@" 2>/dev/null; then
    return 0
  fi
  XDG_RUNTIME_DIR="/run/user/$(id -u)" systemctl --user "$@"
}

# Keep the reader that works when something of the previous one cannot come back.
keep_blindtext() {
  if ! is_input_blindtext; then
    hide_autostart_orca || true
  fi
  restore_reader_switches 2>/dev/null || say "No pude devolver el interruptor del lector de pantalla."
  if [ "$was_active" = active ] &&
    [ "$(administrator is-active blindtext.service 2>/dev/null)" != active ]; then
    administrator restart blindtext.service >/dev/null 2>&1 && sleep 3
  fi
  if [ "$was_active" != active ]; then
    say "No desinstalé nada. blindtext sigue cerrado, como estaba."
  elif [ "$(administrator is-active blindtext.service 2>/dev/null)" = active ]; then
    say "No desinstalé nada: blindtext sigue funcionando."
  else
    say "No desinstalé nada, pero blindtext no volvió a arrancar."
    say "Para tener voz, apretá Alt+F2, escribí orca --replace y apretá Enter."
  fi
  exit 1
}

say "Desinstalando blindtext."
was_active=$(administrator is-active blindtext.service 2>/dev/null)
note_reader_switches
previous=
[ ! -f "$state_orca" ] || previous=$(sed -n 1p "$state_orca")

# Everything that may fail goes first, while there is still a reader.
if ! restore_autostart_orca; then
  say "No pude devolver el autoarranque de Orca. Revisá $orca_autostart."
  keep_blindtext
fi
cinnamon_before=false
! cinnamon_had_reader || cinnamon_before=true
if [ "$previous" = false ] && ! change_reader_gnome false "$cinnamon_before"; then
  say "No pude apagar el lector de pantalla de GNOME."
  keep_blindtext
fi
if [ "$previous" != false ] && ! change_reader_gnome true "$cinnamon_before"; then
  say "No pude dejar encendido el lector de pantalla de GNOME."
  keep_blindtext
fi
# Each desktop has its own switch, and one that was on is enough. Without a clear note of how Orca
# was, nobody may be left without a voice either.
had_reader=1
if [ "$previous" = false ] && ! plasma_had_reader && [ "$cinnamon_before" = false ]; then
  had_reader=0
fi
if [ "$had_reader" -eq 1 ] && ! start_orca && [ "$force" -eq 0 ]; then
  say "Orca no arrancó, y sin él te quedarías sin voz."
  command -v orca >/dev/null 2>&1 || say "No está instalado. Se instala con: sudo apt install orca"
  say "Para desinstalar igual: ./desinstalar.sh --forzar"
  keep_blindtext
fi

administrator disable --now blindtext.service >/dev/null 2>&1
if [ "$(administrator is-active blindtext.service 2>/dev/null)" = active ]; then
  say "No pude apagar el servicio de blindtext."
  keep_blindtext
fi

# Note a step that did not end. What was saved for it stays, to try again.
incomplete=0
leave_pending() {
  say "$1"
  incomplete=1
}

# A file that is not as it was installed is of the user.
remove_installed() { # FILE
  is_recorded "$record_program" "$1"
  case $? in
    0) rm -f -- "$1" && return 0 ;;
    1)
      { [ ! -e "$1" ] && [ ! -L "$1" ]; } || say "Este archivo no es como lo dejó el instalador, y lo dejo: $1"
      return 0
      ;;
  esac
  leave_pending "No pude borrar $1."
}

if [ -e "$record_program" ] || { mkdir -p "${record_program%/*}" &&
  adopt_program "$record_program" "$destination_binary" "$destination_unit" "$destination_autostart"; }; then
  for installed in "$destination_unit" "$destination_binary" "$destination_autostart"; do
    remove_installed "$installed"
  done
else
  leave_pending "No pude anotar los archivos del programa, así que los dejé."
fi
remove_plasma_switch || leave_pending "No pude devolver el interruptor de Plasma."
remove_session_start || leave_pending "No pude quitar el arranque en Xfce."
restore_thunar_view || leave_pending "No pude devolver la vista de Thunar."
remove_menu_extension "$directory/blindtext-menu@blindtext" ||
  leave_pending "No pude quitar la extensión del menú de Cinnamon."
remove_voice_support || leave_pending "No pude borrar las bibliotecas de las voces."
remove_login_voice "$directory" || leave_pending "No pude quitar la voz de la pantalla de ingreso."
remove_own_keyboard || leave_pending "No pude quitar el permiso del teclado."
administrator daemon-reload 2>/dev/null || true
administrator try-restart plasma-kaccess.service 2>/dev/null || true

# The applications' accessibility returns to how it was before installing.
if [ -f "$state_toolkit" ]; then
  if [ "$(sed -n 1p "$state_toolkit")" = false ] &&
    ! gsettings set org.gnome.desktop.interface toolkit-accessibility false 2>/dev/null; then
    leave_pending "No pude devolver la accesibilidad de las aplicaciones."
  else
    rm -f "$state_toolkit"
  fi
fi

# VS Code returns to how it was before installing.
if [ -d "$HOME/.config/blindtext/vscode-before" ]; then
  if ! command -v python3 >/dev/null 2>&1; then
    leave_pending "Falta python3 para devolver los ajustes de VS Code."
  elif ! python3 -I "$directory/vscode-accessibility.py" restore; then
    leave_pending "No pude devolver los ajustes de VS Code."
  fi
fi

if [ "$incomplete" -eq 0 ]; then
  (cd "$HOME/.config/blindtext" && rm -f -- orca-antes cinnamon-antes)
  end_record "$record_program" "$destination_binary" "$destination_unit" "$destination_autostart"
  say "Listo. blindtext quedó desinstalado."
else
  say "La desinstalación quedó a medias. Volvé a correr ./desinstalar.sh para terminarla."
fi
say "Las preferencias quedaron en ~/.config/blindtext/config.toml."
if [ "$had_reader" -eq 0 ]; then
  say "Orca ya estaba apagado cuando se instaló blindtext, así que quedó igual."
  say "Para encenderlo: Super+Alt+S."
else
  if orca_active || start_orca; then
    say "Orca está en marcha de nuevo. Si no lo oís, apretá Alt+F2, escribí orca --replace y apretá Enter."
  else
    say "Orca no habla. Apretá Alt+F2, escribí orca --replace y apretá Enter."
  fi
fi
exit "$incomplete"
