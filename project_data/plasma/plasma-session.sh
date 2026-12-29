# shellcheck shell=sh
plasma_drop_in="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/plasma-kaccess.service.d/blindtext.conf"
plasma_launcher="$HOME/.local/share/blindtext/plasma/orca"
state_plasma="$HOME/.config/blindtext/plasma-before"
# The files that were installed. It needs recorded-files.sh.
record_plasma="$HOME/.config/blindtext/plasma-files"

has_plasma() {
  command -v plasmashell >/dev/null 2>&1 && command -v kwriteconfig6 >/dev/null 2>&1
}

# Turn the saved switch of Plasma on or off.
write_plasma_switch() {
  kwriteconfig6 --file kaccessrc --group ScreenReader --key Enabled --type bool "$1"
}

# Read the saved switch of Plasma. It fails without a clear answer.
read_plasma_switch() {
  value_plasma=$(kreadconfig6 --file kaccessrc --group ScreenReader --key Enabled --default false) || return 1
  case $value_plasma in true | false) printf '%s\n' "$value_plasma" ;; *) return 1 ;; esac
}

# Tell whether the note says how the switch was.
is_plasma_noted() {
  [ -f "$state_plasma" ] && grep -qxE 'true|false' "$state_plasma"
}

# Point the switch to BlindText and keep its previous value.
install_plasma_switch() {
  has_plasma || return 0
  mkdir -p "$(dirname -- "$plasma_drop_in")" "$(dirname -- "$plasma_launcher")" \
    "$(dirname -- "$state_plasma")" || return 1
  # from here on, a file without a record is of the user
  adopt_plasma_files && : >>"$record_plasma" || return 1
  if ! is_plasma_noted; then
    before_plasma=$(read_plasma_switch) && printf '%s\n' "$before_plasma" >"$state_plasma.new" &&
      mv -f -- "$state_plasma.new" "$state_plasma" || return 1
  fi
  offer_file "$record_plasma" 755 "$1/plasma-orca" "$plasma_launcher" &&
    offer_file "$record_plasma" 644 "$1/plasma-kaccess.conf" "$plasma_drop_in" &&
    is_recorded "$record_plasma" "$plasma_launcher" && is_recorded "$record_plasma" "$plasma_drop_in" &&
    write_plasma_switch true
}

# The sums of the only files that the installations without a record left.
older_plasma="047e21a90cf6f6816917cce75e1d335aa1aee0124d4836bb35a1ffe13ff972c8
b96d596c59e16ae1c189c0168bcf06b14a3f10c828260fd8e848e4322439d05a"

# The installations from before noted the switch but not the files, which are theirs unless somebody has changed
# them.
adopt_plasma_files() {
  [ -f "$state_plasma" ] && [ ! -e "$record_plasma" ] || return 0
  : >"$record_plasma.new" || return 1
  for file_plasma in "$plasma_launcher" "$plasma_drop_in"; do
    [ -f "$file_plasma" ] && [ ! -L "$file_plasma" ] || continue
    line_plasma=$(record_line "$file_plasma" "$file_plasma") || return 1
    is_line_of "${line_plasma%% *}" "$older_plasma" || continue
    printf '%s\n' "$line_plasma" >>"$record_plasma.new" || return 1
  done
  mv -f -- "$record_plasma.new" "$record_plasma"
}

# Give the switch back to Orca with its previous value, which is kept until everything is done.
remove_plasma_switch() {
  adopt_plasma_files && remove_recorded "$record_plasma" || return 1
  rmdir -- "$(dirname -- "$plasma_drop_in")" "$(dirname -- "$plasma_launcher")" 2>/dev/null
  if [ ! -f "$state_plasma" ]; then
    rm -f -- "$record_plasma"
    return
  fi
  # Without a clear note the switch stays on, because nobody may be left without a voice.
  before_plasma=true
  plasma_had_reader || before_plasma=false
  if has_plasma; then
    write_plasma_switch "$before_plasma" && [ "$(read_plasma_switch)" = "$before_plasma" ] || return 1
  fi
  rm -f -- "$state_plasma" "$record_plasma"
}

# Tell whether Plasma had its screen reader on before BlindText. What cannot be known counts as on.
plasma_had_reader() {
  if [ -f "$state_plasma" ]; then
    [ "$(sed -n 1p "$state_plasma")" != false ]
  else
    has_plasma && [ "$(read_plasma_switch)" != false ]
  fi
}
