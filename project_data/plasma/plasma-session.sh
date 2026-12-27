plasma_drop_in="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/plasma-kaccess.service.d/blindtext.conf"
plasma_launcher="$HOME/.local/share/blindtext/plasma/orca"
state_plasma="$HOME/.config/blindtext/plasma-before"

has_plasma() {
  command -v plasmashell >/dev/null 2>&1 && command -v kwriteconfig6 >/dev/null 2>&1
}

# Turn the saved switch of Plasma on or off.
write_plasma_switch() {
  kwriteconfig6 --file kaccessrc --group ScreenReader --key Enabled --type bool "$1"
}

# Point the switch to BlindText and keep its previous value.
install_plasma_switch() {
  has_plasma || return 0
  mkdir -p "$(dirname -- "$plasma_drop_in")" "$(dirname -- "$plasma_launcher")" \
    "$(dirname -- "$state_plasma")" || return 1
  if [ ! -f "$state_plasma" ]; then
    kreadconfig6 --file kaccessrc --group ScreenReader --key Enabled --default false \
      >"$state_plasma" || return 1
  fi
  install -m 755 "$1/plasma-orca" "$plasma_launcher" &&
    install -m 644 "$1/plasma-kaccess.conf" "$plasma_drop_in" &&
    write_plasma_switch true
}

# Give the switch back to Orca with its previous value, which is kept until everything is done.
remove_plasma_switch() {
  rm -f -- "$plasma_drop_in" "$plasma_launcher" || return 1
  rmdir -- "$(dirname -- "$plasma_drop_in")" "$(dirname -- "$plasma_launcher")" 2>/dev/null
  [ -f "$state_plasma" ] || return 0
  if [ "$(sed -n 1p "$state_plasma")" = false ] && has_plasma; then
    write_plasma_switch false || return 1
  fi
  rm -f -- "$state_plasma"
}

# Tell whether Plasma had its screen reader on before BlindText.
plasma_had_reader() {
  [ -f "$state_plasma" ] && [ "$(sed -n 1p "$state_plasma")" = true ]
}
