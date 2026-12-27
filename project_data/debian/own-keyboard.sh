# The access to the keyboard that a reader needs in the desktops that do not give the keys to readers.
keyboard_rule=/etc/udev/rules.d/90-blindtext-input.rules
state_keyboard="$HOME/.config/blindtext/keyboard-access"

# Tell whether this computer has one of those desktops.
needs_own_keyboard() {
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

# Note what is going to change before it does, so that a failure or an uninstall can take it back.
note_keyboard_access() {
  [ ! -f "$state_keyboard" ] || return 0
  changes=
  in_keyboard_group
  case $? in 0) ;; 1) changes=member ;; *) return 1 ;; esac
  [ -f "$keyboard_rule" ] || changes="$changes rule"
  mkdir -p "$(dirname -- "$state_keyboard")" && printf '%s\n' "$changes" >"$state_keyboard"
}

# Let this user read the keyboards. RULE is the file of the package, and one that was there stays.
prepare_own_keyboard() { # RULE
  has_own_keyboard && return 0
  note_keyboard_access || return 1
  if sudo groupadd --system --force blindtext &&
    { [ -f "$keyboard_rule" ] || sudo install -D -m 644 "$1" "$keyboard_rule"; } &&
    sudo usermod -aG blindtext "$(id -un)" &&
    sudo udevadm control --reload-rules; then
    return 0
  fi
  remove_own_keyboard || true
  return 1
}

# Take back what was done here. The installers from before wrote one word for both changes.
remove_own_keyboard() {
  [ -f "$state_keyboard" ] || return 0
  changed=$(cat "$state_keyboard") || return 1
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
  case " $changed " in *" rule "* | *" prepared "*) remove_keyboard_rule || return 1 ;; esac
  (cd "$HOME/.config/blindtext" && rm -f -- keyboard-access)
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
  sudo rm -f -- /etc/udev/rules.d/90-blindtext-input.rules && sudo udevadm control --reload-rules
}
