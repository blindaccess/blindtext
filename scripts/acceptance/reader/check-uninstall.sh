#!/usr/bin/env bash
# Install and uninstall a package with the real Orca, in a GNOME session of a new account.
# Usage, as root in the VM: check-uninstall.sh <unpacked package>
# The account `tester` is created for this, with a folder that nobody had, and both are deleted at the end.
set -u
package=$(cd "$1" && pwd) || exit 2
account=tester
if id "$account" >/dev/null 2>&1; then echo "the account $account already exists"; exit 2; fi
permit=/etc/sudoers.d/blindtext-check
if [ -e "$permit" ] || [ -L "$permit" ]; then echo "$permit already exists"; exit 2; fi
rule=/etc/udev/rules.d/90-blindtext-input.rules
rule_note=/var/lib/blindtext/keyboard-rule
# A link would be copied as the file that it names, or lost if it names none.
for kept in "$rule" "$rule_note"; do
    [ ! -L "$kept" ] || { echo "$kept is a link, and it stays as it is"; exit 2; }
done
saved=$(mktemp -d) || exit 1
[ ! -e "$rule" ] || cp -p "$rule" "$saved/rule" || exit 1
[ ! -e "$rule_note" ] || cp -p "$rule_note" "$saved/note" || exit 1
permitted=0
# Take a step of the end, and remember the ones that failed.
unfinished=
undo() { # WHAT COMMAND...
    undone=$1; shift
    "$@" || unfinished="$unfinished
  $undone"
}
# Put a file back from its copy, or take it away if there was none.
restore() { # COPY FILE
    if [ -e "$1" ]; then cp -p -- "$1" "$2"; else rm -f -- "$2"; fi
}
# Every step is taken, and a computer that is not as it was before is a failure of the check.
finish() {
    status=$?
    [ "$permitted" -eq 0 ] || undo "the permission of $account in $permit" rm -f -- "$permit"
    # the rule of the keyboard and its note stay as they were
    undo "the note $rule_note" restore "$saved/note" "$rule_note"
    undo "the rule $rule" restore "$saved/rule" "$rule"
    undo "the rules in use" udevadm control --reload-rules
    loginctl disable-linger "$account"
    loginctl terminate-user "$account" 2>/dev/null
    sleep 2; pkill -KILL -u "$account"; sleep 1
    undo "the account $account" userdel -r "$account" 2>/dev/null
    undo "the folder $place" rmdir -- "$place"
    if [ -n "$unfinished" ]; then
        printf 'This was not put back:%s\nThe copies of before are in %s\n' "$unfinished" "$saved" >&2
        exit 1
    fi
    rm -rf -- "${saved:?}"
    exit "$status"
}
# A folder of an old account with this name is not touched.
place=$(mktemp -d /home/blindtext-check.XXXXXX) && chmod 755 "$place" || exit 1
home=$place/$account
useradd -m -d "$home" -s /bin/bash "$account" || { rmdir -- "$place"; exit 1; }
trap finish EXIT
number=$(id -u "$account")
# With Cinnamon in the computer the installer asks for the keyboard, as an administrator.
(set -C; umask 337; echo "$account ALL=(ALL) NOPASSWD: ALL" >"$permit") || exit 1
permitted=1
loginctl enable-linger "$account"
for _ in $(seq 50); do [ -S "/run/user/$number/bus" ] && break; sleep 0.1; done
cp -R "$package" "$home/package"; chown -R "$account:" "$home/package"

# Run a line of shell in the session of the account.
as() {
    sudo -u "$account" env -i HOME="$home" USER="$account" LANG=es_AR.UTF-8 \
        PATH="${1}/usr/local/bin:/usr/bin:/bin" XDG_RUNTIME_DIR="/run/user/$number" \
        DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$number/bus" WAYLAND_DISPLAY=wayland-0 \
        DISPLAY="${bridge:-}" XAUTHORITY="${cookie:-}" \
        XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland bash -c "cd ~/package && $2" </dev/null 2>&1
}
# Tell which readers there are, and who has the keyboard of the session.
state() {
    keyboard=""
    owner=$(as "" 'gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetConnectionUnixProcessID org.gnome.Orca.KeyboardMonitor' | grep -oE '[0-9]+,' | tr -d ,)
    keyboard=$(ps -o args= -p "${owner:-0}" 2>/dev/null | cut -c1-60)
    active=$(as "" 'systemctl --user is-active blindtext.service')
    echo "[$1] orca: $(pgrep -u "$account" -x orca | wc -l), blindtext: $active, program: $([ -e "$home/.local/bin/blindtext" ] && echo installed || echo removed), keyboard: $keyboard"
}

as "" 'setsid gnome-shell --headless --wayland --virtual-monitor 1280x720 >~/shell.log 2>&1 &'
sleep 6
# Orca asks the X11 bridge of the desktop for the keys.
bridge=:$(find /tmp/.X11-unix -user "$account" -name 'X*' -printf '%f\n' | sort | head -1 | tr -d X)
cookie=$(find "/run/user/$number" -maxdepth 1 -name '.mutter-Xwaylandauth.*' | head -1)
as "" 'dbus-update-activation-environment --systemd WAYLAND_DISPLAY DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE; gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled true; setsid orca >~/orca.log 2>&1 &'
sleep 6
state "before"
as "" './instalar.sh' >"$saved/install.log"; installed=$?
tail -4 "$saved/install.log"
state "installed"
# As after a new login, where only the new reader starts.
pkill -u "$account" -x orca; sleep 1
as "" 'systemctl --user restart blindtext.service'; sleep 4
state "only blindtext"

echo "== an Orca that falls at once"
mkdir "$home/broken"; printf '#!/bin/sh\nexit 1\n' >"$home/broken/orca"; chmod 755 "$home/broken/orca"
as "$home/broken:" './desinstalar.sh'; refused=$?
echo "exit $refused"
sleep 1; state "after refusing"
# nobody else can read, so the reader stays with its keyboard
case $keyboard in */blindtext*) kept_keyboard=1 ;; *) kept_keyboard=0 ;; esac
if [ "$refused" -eq 0 ] || [ "$active" != active ] || [ "$kept_keyboard" -eq 0 ] ||
    [ ! -e "$home/.local/bin/blindtext" ]; then
    echo "the reader did not stay when Orca failed"; exit 1
fi

echo "== the real Orca"
start=$(date +%s)
as "" './desinstalar.sh'; removed=$?
echo "exit $removed, $(($(date +%s) - start)) s"
sleep 1; state "after uninstalling"
as "" 'ls ~/.config/autostart ~/.config/systemd/user 2>/dev/null; gsettings get org.gnome.desktop.a11y.applications screen-reader-enabled'
[ "$installed" -eq 0 ] && [ "$removed" -eq 0 ] && [ ! -e "$home/.local/bin/blindtext" ] &&
    [ "$(pgrep -u "$account" -x orca | wc -l)" -ge 1 ] && case $keyboard in *orca*) true ;; *) false ;; esac
