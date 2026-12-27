# 0113. Identify KWin when the kernel hides its executable

Date: 2026-12-22. Point `f35.007`.

## Context

Before it accepts keys, the reader checks that the accessibility manager
is an installed compositor, by comparing `/proc/PID/exe` with the
allowed files. Debian gives `/usr/bin/kwin_wayland` the `cap_sys_nice`
file capability. The kernel then denies `/proc/PID/exe` to the other
processes of the user, so the reader spoke in Plasma without its
commands.

## Decision

Use other evidence only when the kernel answers "permission denied" for
the executable. All these conditions are required:

- the process belongs to the user, as before;
- its name is `kwin_wayland`;
- its permitted capabilities are exactly `CAP_SYS_NICE`;
- its user namespace map is the same as the reader's, because a process
  can give itself capabilities only inside a namespace of its own;
- the installed `/usr/bin/kwin_wayland` belongs to root, and only root can
  replace it.

The reader reads this evidence through the open process directory, so a
reused PID cannot answer, and repeats the checks when it revalidates.

## Consequences

- Any other failure still rejects the manager, and GNOME keeps the
  comparison of the executable.
- If a distribution grants KWin other capabilities, the reader rejects it
  until this decision is reviewed.
- A root-installed program with the same single capability, started under
  the name of KWin, would pass. A user cannot install one.
