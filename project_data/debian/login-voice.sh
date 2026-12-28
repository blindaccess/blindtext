# shellcheck shell=sh
# The voice of the login screen of Linux Mint, which belongs to the whole computer and needs the password.
# The accounts that asked for it, which the installer of that screen notes.
login_accounts=/usr/local/libexec/blindtext-login/accounts

# Tell whether this computer has that login screen.
needs_login_voice() {
  command -v slick-greeter >/dev/null 2>&1
}

# Put the reader on the login screen for this account.
install_login_voice() { # FOLDER_OF_THE_PACKAGE READER
  sudo sh "$1/login-screens/install-login-reader.sh" enable "$2" "$(id -u)" >/dev/null
}

# Take it away if this account asked for it. It stays while another one needs it.
remove_login_voice() { # FOLDER_OF_THE_PACKAGE
  [ -e "$login_accounts" ] || return 0
  grep -qxF -- "$(id -u)" "$login_accounts"
  case $? in 0) ;; 1) return 0 ;; *) return 1 ;; esac
  sudo sh "$1/login-screens/install-login-reader.sh" disable "$(id -u)"
}
