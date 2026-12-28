# shellcheck shell=sh
# Identify the supported release from os-release.
package_release() {
  case "${ID:-}:${VERSION_ID:-}" in
    debian:13) printf '%s\n' debian13 ;;
    ubuntu:26.04) printf '%s\n' ubuntu26.04 ;;
    linuxmint:27) printf '%s\n' linuxmint27 ;;
    fedora:45) printf '%s\n' fedora45 ;;
    arch:*) printf '%s\n' arch ;;
    *) return 1 ;;
  esac
}

# Tell whether a package made for TARGET also works in LOCAL. What is made in Debian 13 only needs its
# libraries, which the others have in the same or a later version.
package_fits() { # TARGET LOCAL
  case "$1:$2" in
    debian13:ubuntu26.04 | debian13:linuxmint27) return 0 ;;
    *) [ "$1" = "$2" ] ;;
  esac
}
