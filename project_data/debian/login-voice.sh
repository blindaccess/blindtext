# shellcheck shell=sh
# The voice of the login screen of Linux Mint, which belongs to the whole computer and needs the password.
state_login="${HOME:?}/.config/blindtext/login-voice"

# Tell whether this computer has that login screen.
needs_login_voice() {
  command -v slick-greeter >/dev/null 2>&1
}

# Put the reader on the login screen and note it, so that an uninstall takes it away.
install_login_voice() { # FOLDER_OF_THE_PACKAGE READER
  sudo sh "$1/login-screens/install-login-reader.sh" enable "$2" >/dev/null &&
    printf 'installed\n' >"$state_login"
}

# Take it away only if it was put here.
remove_login_voice() { # FOLDER_OF_THE_PACKAGE
  [ -f "$state_login" ] || return 0
  sudo sh "$1/login-screens/install-login-reader.sh" disable && rm -f -- "${state_login:?}"
}
