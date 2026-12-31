#!/usr/bin/env bash
# Update the reader of a private home with a package whose last step fails. The version that worked
# has to come back. Usage, in the VM: check-failed-update.sh <unpacked package>
set -euo pipefail
bundle=$(realpath "$1")
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch"/{bin,home}
# A service manager that only remembers whether the reader runs.
cat >"$scratch/bin/systemctl" <<'SH'
#!/bin/sh
case "$*" in
    '--user is-active blindtext.service') cat "$HOME/service" 2>/dev/null || echo inactive ;;
    '--user restart blindtext.service') echo active >"$HOME/service" ;;
    '--user disable --now blindtext.service') echo inactive >"$HOME/service" ;;
    '--user show -p NRestarts --value blindtext.service') echo 0 ;;
esac
SH
# The entry of the desktop cannot be copied once the home says so.
cat >"$scratch/bin/install" <<'SH'
#!/bin/sh
case "$*" in
    */blindtext-autostart.desktop)
        if [ -e "$HOME/broken" ]; then
            # the new program was already in its place
            for new in /tmp/bundle/blindtext /tmp/bundle/blindtext-generico; do
                [ -x "$HOME/.local/bin/blindtext" ] && cmp -s "$HOME/.local/bin/blindtext" "$new" &&
                    touch "$HOME/reached"
            done
            exit 1
        fi ;;
esac
exec /usr/bin/install "$@"
SH
# A computer with Cinnamon asks for the keyboard, and nothing of this one has to change.
printf '#!/bin/sh\nexit 0\n' >"$scratch/bin/sudo"
chmod +x "$scratch/bin/"*
# shellcheck disable=SC2016 # the shell of the sandbox expands it
bwrap --unshare-net --die-with-parent --clearenv --ro-bind / / --dev /dev --proc /proc \
    --tmpfs /tmp --bind "$scratch/home" "$HOME" --ro-bind "$bundle" /tmp/bundle \
    --ro-bind "$scratch/bin" /tmp/fixture-bin --setenv HOME "$HOME" \
    --setenv XDG_CONFIG_HOME "$HOME/config" --setenv XDG_RUNTIME_DIR /tmp \
    --setenv GSETTINGS_BACKEND keyfile --setenv PATH /tmp/fixture-bin:/usr/bin:/bin \
    bash -euo pipefail -c '
    installed="$HOME/.local/bin/blindtext"
    /tmp/bundle/instalar.sh </dev/null >/dev/null
    [[ $(cat "$HOME/service") == active ]]
    echo "the version that worked" >"$installed"
    cp "$installed" "$HOME/worked"
    touch "$HOME/broken"
    if /tmp/bundle/instalar.sh </dev/null >"$HOME/update.log"; then echo "the update did not fail"; exit 1; fi
    tail -3 "$HOME/update.log"
    [[ -e $HOME/reached ]] || { echo "the update failed before copying the program"; exit 1; }
    cmp "$installed" "$HOME/worked"
    [[ $(cat "$HOME/service") == active ]]
    [[ -f $XDG_CONFIG_HOME/autostart/blindtext-autostart.desktop ]]
    echo "The version that worked came back, and it still starts with the session."
'
