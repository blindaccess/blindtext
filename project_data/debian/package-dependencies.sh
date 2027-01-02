# shellcheck shell=sh
# Select the packages and manager of this distribution. The reader works without the optional one.
# shellcheck disable=SC2034 # the scripts that load this file read them
select_package_dependencies() {
  case "$ID" in
    debian|ubuntu|linuxmint)
      distribution=Debian
      optional=librubberband2
      if [ "$ID" = ubuntu ]; then
        distribution=Ubuntu
        optional=librubberband3
      elif [ "$ID" = linuxmint ]; then
        distribution="Linux Mint"
        optional=librubberband3
      fi
      package_manager=apt
      requirements="at-spi2-core libespeak-ng1 libpipewire-0.3-0t64 libxkbcommon0
        pipewire-bin wireplumber gsettings-desktop-schemas libglib2.0-bin"
      # Without the desktop's own service, the layout of the keyboard is asked with this program.
      if command -v cinnamon >/dev/null 2>&1 || command -v xfce4-session >/dev/null 2>&1; then
        requirements="$requirements x11-xkb-utils"
      fi
      ;;
    fedora)
      distribution=Fedora
      package_manager=dnf5
      optional=rubberband-libs
      requirements="at-spi2-core diffutils espeak-ng pipewire pipewire-utils wireplumber
        libxkbcommon gsettings-desktop-schemas glib2"
      ;;
    arch)
      distribution="Arch Linux"
      package_manager=pacman
      optional=rubberband
      requirements="at-spi2-core diffutils espeak-ng pipewire wireplumber libxkbcommon
        gsettings-desktop-schemas glib2"
      ;;
    *) return 1 ;;
  esac
}

# Ask the native package database whether a dependency is installed.
runtime_package_installed() {
  case "$package_manager" in
    apt) dpkg-query -W -f="\${Status}" "$1" 2>/dev/null | grep -q "install ok installed" ;;
    dnf5) rpm -q "$1" >/dev/null 2>&1 ;;
    pacman) pacman -Q "$1" >/dev/null 2>&1 ;;
  esac
}

# Print the given packages that are not installed.
missing_packages() {
  for bundle in "$@"; do
    runtime_package_installed "$bundle" || printf ' %s' "$bundle"
  done
}

# Bring packages without installing them, so that they can be put back without the network.
download_runtime_packages() {
  sudo apt-get -q -o Dpkg::Use-Pty=false -o APT::Color=false install -y --reinstall --download-only "$@"
}

# Install only the missing packages with readable terminal output.
install_runtime_packages() {
  case "$package_manager" in
    apt) sudo apt-get -q -o Dpkg::Use-Pty=false -o Dpkg::Progress-Fancy=false \
      -o APT::Color=false install -y "$@" ;;
    dnf5) sudo dnf5 --quiet --color=never -y install "$@" ;;
    pacman) sudo pacman --noconfirm --noprogressbar --color never --needed -S "$@" ;;
  esac
}
