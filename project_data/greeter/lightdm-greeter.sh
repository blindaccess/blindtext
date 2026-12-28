#!/bin/sh
# Run the greeter of LightDM with speech. LightDM calls it with the greeter and its arguments.
reader=/usr/local/libexec/blindtext-login/login-reader.sh
# Ubuntu and Linux Mint start the bus of the greeter with this program, and the reader needs the same bus.
session=/usr/lib/lightdm/lightdm-greeter-session
[ ! -x "$session" ] || exec "$session" "$reader" "$@"
exec "$reader" "$@"
