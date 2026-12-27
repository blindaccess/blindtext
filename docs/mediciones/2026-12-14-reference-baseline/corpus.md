# Baseline recordings by date and machine

The scenarios in `f01.005` through `f01.015` have dated results
from Debian VM 201 on an Intel Core i5-1240P. The recording reports
name the guest allocation and audio path. The seven later desktop
and browser captures use the same private GNOME, AT-SPI and null-sink
setup. Follow each report for its fixture, keyboard profile, versions
and trace files.

- November 17, 2026. Voice cutoff, character echo and GTK4 list
  navigation with BlindText and Orca, on four vCPUs with PipeWire
  1.6.11. [Report and aggregates](../2026-11-17-hito1-orca.md).
- December 13, 2026. The GTK3 dialog comparison, idle focus,
  accessibility round trips and sustained arrows, on four vCPUs
  with a CPU limit of two. [Desktop measurements](../2026-12-13-desktop-baselines/README.md).
- December 13, 2026. Orca with Speech Dispatcher and eSpeak NG
  in the Firefox File menu, a long Chromium page, a 100,000-line
  VS Code file, VTE, a new window, idle focus and the 10,000-row
  table. The report records timing with Insert and Caps Lock and
  links the two readers' corrected Chromium comparison.
  [Orca measurements](../2026-12-13-orca-desktop/README.md).
- December 13, 2026. BlindText's corresponding desktop checks at
  eight vCPUs. The tests preserve the spoken behavior for each
  key and which scenario ran. The idle timing on four vCPUs is in
  the desktop measurements above.
  BlindText test results.
- December 13, 2026. Character echo at 83 ms and 667 ms on four
  vCPUs with a CPU limit of two. Each cadence has its own samples,
  percentiles and version records.
  [Echo series](../2026-12-13-echo-series/README.md).
- December 14, 2026. Recalibrated Firefox heading jumps and the
  GTK3 Tab scenario, on four vCPUs with a CPU limit of two.
  [Reference measurements](README.md).

These reports cover the publication of the captured results under
`f01.019`. The 1,000-valid-sample requirement per scenario belongs
to `f01.004`.
