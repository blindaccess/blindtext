#!/bin/sh
# Start the reader in the desktops that have no switch for it, and stop it with their session.

# Plasma has a switch. This is only for one that came after the installation, which nobody has prepared.
switch=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/plasma-kaccess.service.d/blindtext.conf
case ":${XDG_CURRENT_DESKTOP:-}:" in *:KDE:*) [ ! -e "$switch" ] || exit 0 ;; esac

# Not every desktop tells its screen to the services.
for name in DISPLAY WAYLAND_DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE; do
  eval "[ -z \"\${$name:-}\" ]" || systemctl --user import-environment "$name"
done

trap 'systemctl --user stop blindtext.service; exit 0' HUP INT TERM
systemctl --user start --wait blindtext.service &
wait "$!"
