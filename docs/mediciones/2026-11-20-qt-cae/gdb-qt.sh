#!/bin/sh
# Runs the Qt test application inside gdb and keeps the stack if it crashes.
cd "$HOME/blindtext-worktree-agent-a0a002ed7d08ba41a"
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 QT_QPA_PLATFORM=wayland
export DEBUGINFOD_URLS=https://debuginfod.debian.net
exec gdb -q -batch -ex "set debuginfod enabled on" -ex "set pagination off" -ex "handle SIGPIPE nostop noprint" -ex run -ex "bt 40" -ex "info sharedlibrary libQt6Gui" -ex "x/6i \$pc-12" --args python3 scripts/aplicacion-toolkit.py qt "$1" 1000
