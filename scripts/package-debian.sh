#!/bin/sh
# Keep the established Debian packaging entry point.
directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
exec "$directory_script/package-linux.sh" "$@"
