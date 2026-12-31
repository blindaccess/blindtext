# shellcheck shell=sh
# The access to the keyboard that a reader needs in the desktops that do not give the keys to readers.
keyboard_rule=/etc/udev/rules.d/90-blindtext-input.rules
# The sum of the rule that an installation left, for all the accounts: the one that leaves last removes it.
keyboard_rule_note=/var/lib/blindtext/keyboard-rule
state_keyboard="$HOME/.config/blindtext/keyboard-access"
# The sums of the rules that were published before that note.
older_keyboard_rules="452f627046085d6c7d97c411dc619af487d6d609de07ceffae3b8e9782ba1632
8e010cf8a4cc717bb5a07fd3f58b45903058c3baf5f619a2f3119b16db73364a"

# Tell whether this computer has one of those desktops.
needs_own_keyboard() {
  has_cinnamon || command -v xfce4-session >/dev/null 2>&1
}

has_cinnamon() {
  command -v cinnamon >/dev/null 2>&1
}

# Tell whether the user is in the group. Fails with 2 if that cannot be known.
in_keyboard_group() {
  groups_user=$(id -nG "$(id -un)") || return 2
  case " $groups_user " in *" blindtext "*) return 0 ;; esac
  return 1
}

# Tell whether the user already has the access, which starts with the next session.
has_own_keyboard() {
  [ -f "$keyboard_rule" ] && in_keyboard_group
}

# What this run changes, and the note of the runs before, which an uninstall takes back too.
changes_keyboard=
note_before=

# Note what is going to change before it does, so that a failure or an uninstall can take it back.
note_keyboard_access() {
  note_before=
  [ ! -f "$state_keyboard" ] || note_before=$(cat "$state_keyboard") || return 1
  changes_keyboard=
  in_keyboard_group
  case $? in 0) ;; 1) changes_keyboard=member ;; *) return 1 ;; esac
  [ -f "$keyboard_rule" ] || changes_keyboard="$changes_keyboard rule"
  write_keyboard_note "$note_before $changes_keyboard"
}

# Write the note at once, or delete it when it has nothing.
write_keyboard_note() { # NOTE
  if [ -z "$(printf '%s' "$1" | tr -d ' ')" ]; then
    (cd "$(dirname -- "$state_keyboard")" 2>/dev/null && rm -f -- keyboard-access) || true
    return 0
  fi
  mkdir -p "$(dirname -- "$state_keyboard")" && printf '%s\n' "$1" >"$state_keyboard.new" &&
    mv -f -- "$state_keyboard.new" "$state_keyboard"
}

# Wait for the turn of this account: another one may be leaving the group and removing the rule. The folder can
# be read by everybody, and nothing is written for the lock.
take_keyboard_turn() {
  [ -d "${keyboard_rule%/*}" ] || return 0
  exec 8<"${keyboard_rule%/*}" && flock -x -w 60 8
}

leave_keyboard_turn() {
  exec 8<&-
}

# Let this user read the keyboards. RULE is the file of the package, and one that was there stays.
prepare_own_keyboard() { # RULE
  take_keyboard_turn && add_own_keyboard "$1"
  status_keyboard=$?
  leave_keyboard_turn
  return "$status_keyboard"
}

add_own_keyboard() { # RULE
  has_own_keyboard && return 0
  note_keyboard_access || return 1
  if sudo groupadd --system --force blindtext &&
    { [ -f "$keyboard_rule" ] || { sudo install -D -m 644 "$1" "$keyboard_rule" && note_keyboard_rule; }; } &&
    sudo usermod -aG blindtext "$(id -un)" &&
    sudo udevadm control --reload-rules; then
    return 0
  fi
  take_back_run || true
  return 1
}

# Take back only what this run did, for an installation that does not end.
undo_own_keyboard() {
  take_keyboard_turn && take_back_run
  status_keyboard=$?
  leave_keyboard_turn
  return "$status_keyboard"
}

take_back_run() {
  take_back_keyboard "$changes_keyboard" && write_keyboard_note "$note_before"
}

# Take back everything that was done here.
remove_own_keyboard() {
  [ -f "$state_keyboard" ] || return 0
  take_keyboard_turn && changed=$(cat "$state_keyboard") && take_back_keyboard "$changed" &&
    write_keyboard_note ""
  status_keyboard=$?
  leave_keyboard_turn
  return "$status_keyboard"
}

# Leave for all the accounts that the rule was installed, and how.
note_keyboard_rule() {
  sha256sum <"$keyboard_rule" | sudo sh -c 'mkdir -p -- "${1%/*}" && cat >"$1.new" && chmod 644 "$1.new" &&
    mv -f -- "$1.new" "$1"' sh "$keyboard_rule_note"
}

# Tell whether an installation left the rule that is there. 2 says that nobody can know.
is_rule_noted() {
  [ -e "$keyboard_rule_note" ] || return 1
  rule_noted=$(cat -- "$keyboard_rule_note") && rule_now=$(sha256sum <"$keyboard_rule") || return 2
  [ "$rule_noted" = "$rule_now" ]
}

# Leave that note for a rule from before it, if it is one of the published ones. Any other one is of whoever
# administers the computer, and it stays.
adopt_keyboard_rule() {
  [ ! -e "$keyboard_rule_note" ] || return 0
  rule_now=$(sha256sum <"$keyboard_rule") || return 1
  if printf '%s\n' "$older_keyboard_rules" | grep -qxF -- "${rule_now%% *}"; then
    note_keyboard_rule
  else
    echo "Dejo $keyboard_rule, porque no es como la instala Blindtext."
  fi
}

# Undo some changes. The installers from before wrote one word for both, and only this account knew of the rule.
take_back_keyboard() { # CHANGES
  changed=$1
  case " $changed " in
    *" member "* | *" prepared "*)
      in_keyboard_group
      case $? in
        0) sudo gpasswd -d "$(id -un)" blindtext >/dev/null || return 1 ;;
        1) ;;
        *) return 1 ;;
      esac
      ;;
  esac
  if [ ! -e "$keyboard_rule" ]; then
    forget_keyboard_rule
    return
  fi
  case " $changed " in
    *" rule "* | *" prepared "*) adopt_keyboard_rule || return 1 ;;
  esac
  is_rule_noted
  case $? in 0) remove_keyboard_rule ;; 1) ;; *) return 1 ;; esac
}

# Delete the rule when nobody else is in the group. If that cannot be known, it stays.
remove_keyboard_rule() {
  members=$(getent group blindtext)
  # 2 says that there is no such group
  case $? in 0) ;; 2) members=: ;; *) return 1 ;; esac
  [ -n "$members" ] || return 1
  others=$(printf '%s\n' "${members##*:}" | tr , '\n' | grep -vxF -- "$(id -un)" | tr -d '\n')
  [ -z "$others" ] || return 0
  # an account may have the group as its own, and then the list does not name it
  number=$(printf '%s\n' "$members" | cut -d: -f3)
  if [ -n "$number" ]; then
    accounts=$(getent passwd) || return 1
    ! printf '%s\n' "$accounts" | cut -d: -f4 | grep -qxF -- "$number" || return 0
  fi
  sudo rm -f -- /etc/udev/rules.d/90-blindtext-input.rules && forget_keyboard_rule
}

# Make the system forget a rule that is already deleted. Its note goes last, so that a step that fails is
# tried again by the next removal.
forget_keyboard_rule() {
  [ ! -e "${keyboard_rule_note:?}" ] ||
    { sudo udevadm control --reload-rules && sudo rm -f -- "$keyboard_rule_note"; }
}
