# shellcheck shell=sh
orca_autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/orca-autostart.desktop"
backup_orca="$orca_autostart.blindtext-antes"
state_cinnamon="$HOME/.config/blindtext/cinnamon-antes"

input_blindtext() {
  printf '[Desktop Entry]\nType=Application\nName=Orca\nHidden=true\nX-BlindText=true\n'
}

is_input_blindtext() {
  [ ! -L "$orca_autostart" ] && input_blindtext | cmp -s - "$orca_autostart"
}

hide_autostart_orca() {
  if is_input_blindtext; then
    return 0
  fi
  if [ -e "$backup_orca" ] || [ -L "$backup_orca" ] || [ -d "$orca_autostart" ]; then
    return 1
  fi
  mkdir -p "$(dirname -- "$orca_autostart")" || return 1
  temporary_orca=$(mktemp "$orca_autostart.XXXXXXXX") || return 1
  if ! input_blindtext >"$temporary_orca"; then
    rm -f -- "$temporary_orca"
    return 1
  fi
  if [ -e "$orca_autostart" ] || [ -L "$orca_autostart" ]; then
    if ! cp -P -- "$orca_autostart" "$backup_orca"; then
      rm -f -- "$temporary_orca"
      return 1
    fi
  fi
  if ! mv -fT -- "$temporary_orca" "$orca_autostart"; then
    rm -f -- "$temporary_orca" "$backup_orca"
    return 1
  fi
}

restore_autostart_orca() {
  if is_input_blindtext; then
    if [ -e "$backup_orca" ] || [ -L "$backup_orca" ]; then
      mv -fT -- "$backup_orca" "$orca_autostart"
    else
      rm -f -- "$orca_autostart"
    fi
  elif [ -e "$backup_orca" ] || [ -L "$backup_orca" ]; then
    say "Tu entrada de Orca cambió. El respaldo está en $backup_orca."
  fi
}

# Tell whether Cinnamon had its reader on before. Without a note nobody may be left without a voice.
cinnamon_had_reader() {
  command -v cinnamon >/dev/null 2>&1 && [ "$(cat "$state_cinnamon" 2>/dev/null)" != false ]
}

# Turn the switch of the readers on or off. Cinnamon also has one of its own, with its own value.
change_reader_gnome() { # GNOME [CINNAMON]
  if command -v cinnamon >/dev/null 2>&1; then
    gsettings set org.cinnamon.desktop.a11y.applications screen-reader-enabled "${2:-$1}" || return 1
  fi
  gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled "$1" &&
    [ "$(gsettings get org.gnome.desktop.a11y.applications screen-reader-enabled)" = "$1" ]
}

# Note the switches of the readers as they are now, to put them back if nothing changes in the end.
note_reader_switches() {
  switch_cinnamon=
  ! command -v cinnamon >/dev/null 2>&1 ||
    switch_cinnamon=$(gsettings get org.cinnamon.desktop.a11y.applications screen-reader-enabled 2>/dev/null)
  switch_gnome=$(gsettings get org.gnome.desktop.a11y.applications screen-reader-enabled 2>/dev/null)
}

# Put back the switches that were noted.
restore_reader_switches() {
  put_back_switch org.cinnamon.desktop.a11y.applications "$switch_cinnamon" &&
    put_back_switch org.gnome.desktop.a11y.applications "$switch_gnome"
}

# Write a switch that had a clear value.
put_back_switch() { # SCHEMA VALUE
  case $2 in true | false) gsettings set "$1" screen-reader-enabled "$2" ;; esac
}

# Where the system tells which sessions are open.
sessions_folder=/run/systemd/sessions

# Tell whether the user has at most one desktop open.
only_desktop() {
  desktops=0
  for session in "$sessions_folder"/*; do
    grep -qx "UID=$(id -u)" "$session" 2>/dev/null || continue
    ! grep -qxE 'TYPE=(wayland|x11|mir)' "$session" || desktops=$((desktops + 1))
  done
  [ "$desktops" -le 1 ]
}

# Tell whether a process is on the screen of this session. From a console there is none to compare,
# and the Orca of Debian erases its own variables: it only counts if there is no other desktop.
on_this_screen() {
  for screen in WAYLAND_DISPLAY DISPLAY; do
    eval "own_screen=\${$screen:-}"
    [ -n "$own_screen" ] || continue
    its_screen=$(tr '\0' '\n' <"/proc/$1/environ" 2>/dev/null | sed -n "s/^$screen=//p")
    if [ -z "$its_screen" ]; then
      only_desktop
    else
      [ "$its_screen" = "$own_screen" ]
    fi
    return
  done
  only_desktop
}

# Say the process that has a name in the bus, if any.
owner_process() {
  gdbus call --session --timeout 2 --dest org.freedesktop.DBus \
    --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.GetConnectionUnixProcessID "$1" 2>/dev/null |
    sed -n 's/^(uint32 \([0-9][0-9]*\),)$/\1/p'
}

# Tell whether Orca runs on this screen. The one of Debian 13 has no name in the bus, so it is also
# looked for by its process, as Orca itself does to find another one.
orca_active() {
  for process_orca in $(owner_process org.gnome.Orca.Service) \
    $(owner_process org.gnome.Orca1.Service) $(pgrep -u "$(id -u)" -x orca 2>/dev/null); do
    ! on_this_screen "$process_orca" || return 0
  done
  return 1
}

# Tell whether Orca goes on, because one that falls soon does not count.
orca_stays() {
  for _ in 1 2 3 4 5; do
    orca_active || return 1
    sleep 1
  done
  orca_active
}

# Start Orca unless it is already reading, and tell whether it stays.
start_orca() {
  ! orca_active || ! orca_stays || return 0
  command -v orca >/dev/null 2>&1 || return 1
  nohup orca --replace </dev/null >/dev/null 2>&1 &
  waits=0
  until orca_active; do
    [ "$waits" -lt 30 ] || return 1
    sleep 0.5
    waits=$((waits + 1))
  done
  orca_stays
}

# Print the processes of Orca on this screen. From a console nobody can tell of which screen they are.
own_orcas() {
  [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] || return 0
  for process_orca in $(pgrep -u "$(id -u)" -x orca 2>/dev/null); do
    ! on_this_screen "$process_orca" || printf '%s\n' "$process_orca"
  done
}

# Note the Orca that this installation wakes, right after its switch: GNOME starts it at once. One that comes
# later is of the user, who may need a voice.
note_woken_orca() { # WAS_ACTIVE
  woken_orca=
  [ "$1" -eq 0 ] || return 0
  for _ in 1 2 3 4 5 6; do
    woken_orca=$(own_orcas)
    [ -z "$woken_orca" ] || return 0
    sleep 0.5
  done
}

# Close the Orca that was noted, because two readers would speak.
close_new_orca() {
  for process_orca in $(own_orcas); do
    ! printf '%s\n' "${woken_orca:-}" | grep -qxF -- "$process_orca" || kill "$process_orca" 2>/dev/null || true
  done
}

# Return the accessibility of the applications to how it was. A note that cannot be read stays, to try again.
restore_application_access() { # NOTE
  [ -e "$1" ] || return 0
  access_before=$(sed -n 1p "$1") || return 1
  if [ "$access_before" = false ]; then
    gsettings set org.gnome.desktop.interface toolkit-accessibility false 2>/dev/null || return 1
  fi
  rm -f -- "$1"
}

# Return the settings of VS Code to how they were.
restore_editor_access() { # FOLDER_OF_THE_PACKAGE
  [ -d "$HOME/.config/blindtext/vscode-before" ] || return 0
  if ! command -v python3 >/dev/null 2>&1; then
    say "Falta python3 para devolver los ajustes de VS Code."
    return 1
  fi
  python3 -I "$1/vscode-accessibility.py" restore
}

recover_orca() {
  restore_autostart_orca || say "No pude restaurar la entrada de Orca."
  change_reader_gnome true || say "No pude encender el lector de pantalla de GNOME."
  start_orca
}
