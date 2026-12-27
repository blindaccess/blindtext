# 0115. Lists do not prefetch their neighbouring rows

Date: 2026-12-22. Points `f06.024` and `f06.036`.

## Context

The plan asked to load the siblings of the focused row ahead of the next
key, with low priority, and to measure hits and round trips. The
[measurement of 2026-11-20](../mediciones/2026-11-20-adelantos-f06.md)
found no audible gain in GTK4 and left GTK3, Qt, Firefox and Chromium
to be measured.

## Decision

Do not prefetch. With VM 201 at the reference allocation, a list of 40
rows and 24 arrow keys, the most that a prefetch could save is the wait
between the focus event and the speech order:

- GTK3: 0.32 ms of median, 1.13 ms at p95.
- Qt: 0.62 ms of median, 0.93 ms at p95.
- Firefox: 0.03 ms of median, 0.04 ms at p95.
- Chromium: 0.04 ms of median, 0.12 ms at p95.

The first audible frame arrives 11 to 14 ms after the event, so nobody
can hear that gain. Each arrow key would add at least one round trip to
the application, and holding the arrow would discard most of them.

## Consequences

- There are no prefetches to prioritize, bound or cancel. The point is
  settled by measurement, not by code.
- Reopen it if a real application keeps the first word waiting for its
  reply by more than a few milliseconds.

Data and script.
