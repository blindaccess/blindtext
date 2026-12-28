# shellcheck shell=sh
# The start of the reader in Xfce, and in a Plasma that is installed later. It needs recorded-files.sh.
session_autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/blindtext-session.desktop"
session_starter="$HOME/.local/share/blindtext/session-start.sh"
record_session="$HOME/.config/blindtext/session-files"

# Write the entry with the path of this account. A space or a sign in it needs its quotes.
session_entry() { # MODEL
  quoted=$(printf '%s' "$session_starter" | sed 's/[\\"`$]/\\\\&/g; s/[\\&|]/\\&/g')
  sed "s|@START@|\"$quoted\"|" "$1"
}

# Leave the entry and its script in this account. The files of the user stay, and then it fails, because the
# entry would open something else, or nothing.
install_session_start() { # FOLDER_OF_THE_PACKAGE
  mkdir -p "$(dirname -- "$session_autostart")" "$(dirname -- "$session_starter")" \
    "$(dirname -- "$record_session")" || return 1
  model_session=$(mktemp) || return 1
  session_entry "$1/blindtext-session.desktop" >"$model_session" &&
    offer_file "$record_session" 755 "$1/session-start.sh" "$session_starter" &&
    is_recorded "$record_session" "$session_starter" && [ -x "$session_starter" ] &&
    offer_file "$record_session" 644 "$model_session" "$session_autostart" &&
    is_recorded "$record_session" "$session_autostart"
  status_session=$?
  rm -f -- "$model_session"
  return "$status_session"
}

# Remove what was left here.
remove_session_start() {
  remove_recorded "$record_session" || return 1
  rm -f -- "$record_session"
}
