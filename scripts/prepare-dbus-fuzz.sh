#!/bin/sh
# Seed the decoder campaign with the recorded GTK, Firefox and Chromium messages.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
corpus=${1:-$root/fuzz/corpus/dbus_decoder}
mkdir -p -- "$corpus"
for provider in gtk4 firefox chromium; do
  for recording in registration focus; do
    destination="$corpus/$provider-$recording.dbus"
    # Preserve any seeds already present in the campaign.
    if [ ! -e "$destination" ]; then
      cp -- "$root/crates/infrastructure_dbus/tests/recorded/$provider/$recording.dbus" "$destination"
    fi
  done
done
printf '%s\n' "Decoder seed corpus prepared in $corpus."
