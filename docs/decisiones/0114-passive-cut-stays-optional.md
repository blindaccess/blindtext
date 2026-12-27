# 0114. The passive cut stays optional and is not recommended

Date: 2026-12-22. Point `f08.051`.

## Context

A passive `evdev` reader can cut speech before the desktop keyboard
monitor reports the key. It must be able to read every keyboard, so it
sees passwords. The plan asks to recommend it only if measurements
justify that.

## Decision

Keep it off by default and do not recommend it. For the same key, with VM
201 at the reference allocation, it gains:

- GNOME 48.7: 0.35 to
  0.44 ms of median, 0.7 to 2.5 ms at p95.
- Plasma 6.3.6:
  0.18 to 0.35 ms of median, 0.7 to 1.2 ms at p95.

The audio cycle that follows the cut took 21.3 ms, so nobody can hear
this gain.

## Consequences

- The keyboard monitor remains the only recommended path in GNOME and
  Plasma.
- Repeat the comparison if the audio cycle drops below a few
  milliseconds.

On 2026-12-25: no preference turns on this cut. It lives in `infrastructure_input` with its tests and
its example, like the key repeater of a held reader key was until [decision 0133](0133-what-the-strict-audit-changed.md).
