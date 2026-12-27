# 0120. A keyboard monitor for the sessions that lack one

Date: 2026-12-23. It covers f08.010, f08.035, f08.036, f08.046,
f26.025 and f26.026.

## Context

GNOME and KDE offer `org.freedesktop.a11y.KeyboardMonitor`. Sway, Hyprland
and other wlroots compositors do not, and neither do X11 desktops such as
Xfce, so the reader had no keys there.

## Decision

- The reader serves the same D-Bus interface to itself. The rest of the
  input path does not change, and the rules of the grabs are the same.
- One thread captures the keyboards with `evdev` and returns through one
  `uinput` keyboard whatever the reader does not take.
- It starts only when all of these are true: there is a graphical session,
  the desktop is not GNOME or KDE, nobody owns
  `org.freedesktop.a11y.Manager`, and the user may read the keyboards and
  write to `uinput`. The optional udev rule of f08.039 gives that access.
- The layout comes from the compositor: every client that asks for the
  keyboard receives it, also when it changes. The thread follows the
  modifiers itself, because it sees every key.
- In X11 the layout comes from the server through Debian's `xkbcomp`. A
  small client without libraries watches the root window, and the thread
  asks again after each change. This is needed at login: Xfce sets its own
  layout after the reader has started.
- X11 needs no `DeviceEventController`. The registry's old interface would
  be a second input path with other rules.
- Num Lock and Caps Lock are always reported as Mod2 and Lock.
- A keyboard is captured only while none of its keys is down.
- Before each press the thread checks that the user owns the visible
  terminal. In another person's session it frees the keyboards, and the
  reader does not learn that key.
- While the compositor has no keyboard, as after another terminal, the
  thread taps `KEY_UNKNOWN` every 200 ms in this user's terminals. Hyprland
  would otherwise lose the first key.
- Since 2026-12-25 it also copies the wheels of those keyboards, and it says
  once when it could not capture any ([0133](0133-what-the-strict-audit-changed.md)).
- The reader trusts its own process as the owner of the interface only when
  it started this service. The bus takes the process from the kernel.

## Consequences

- If the reader dies, the kernel frees every keyboard at once.
- A change of group through the compositor's own commands, such as
  `xkb_switch_layout` in Sway, is not visible: Wayland sends the active
  group only to the focused window. Changes made with a key are followed.
- Settings that Sway ties to one keyboard's identifier do not apply to the
  virtual keyboard.
- A device that is a keyboard and a pointer at once is not captured. It
  keeps working, but without the reader's commands.
- While a keyboard is captured, its lights do not follow the locks.

On 2026-12-25 [decision 0133](0133-what-the-strict-audit-changed.md) changed this keyboard:
it asks logind for the visible session, accepts keyboards with a volume control or a wheel, repeats
held keys, says the real locks and does not stop with Ctrl+Z.
