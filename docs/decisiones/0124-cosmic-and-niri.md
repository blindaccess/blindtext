# 0124. COSMIC and niri are trusted compositors

Date: 2026-12-23.

## Context

COSMIC and niri serve `org.freedesktop.a11y.KeyboardMonitor`, like GNOME and
KDE. BlindText checks the executable that owns that name before it trusts
its keys, and the list only had `gnome-shell` and `kwin_wayland`. In COSMIC
and niri the reader spoke, but no command worked.

Two more differences appeared after adding them:

- GNOME, KDE and niri keep from the applications every key pressed together
  with a reader key. COSMIC keeps only the combinations that the reader
  declares, and it compares the state of the locks too. The T of Insert+T
  reached the application.
- COSMIC sends the symbol that the locks produce. With Caps Lock as the
  reader key, the command arrives as a capital T with the lock on.

## Decision

- `/usr/bin/cosmic-comp` and `/usr/bin/niri` join the list. The rest of the
  check does not change: same user, same process and same owner.
- In COSMIC the reader declares each reader key with the printable, editing,
  function and keypad keys, alone and with Shift, Control or both. The list
  is built once, when the monitor opens or the reader key changes.
- A command that does not match exactly is searched again without Caps Lock
  and Num Lock, only while a reader key is down. Plain keys keep the
  meaning of their locks.

## Consequences

- Commands work in both compositors and their keys do not reach the
  application.
- In COSMIC a double tap of Insert does not reach the application, because
  the compositor always keeps the modifier. Insert+Backspace and then
  Insert does it.
- The second search also helps in the other desktops when Num Lock or Caps
  Lock is on.
- A combination of Alt or Super with a reader key is not declared in COSMIC.
  The reader has no command that uses it.

On 2026-12-25 [decision 0133](0133-what-the-strict-audit-changed.md): Num Lock no longer
takes the web keys away, and Caps Lock leaves the arrows. A letter pressed alone still changes with Caps Lock.
