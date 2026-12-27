# Orca desktop baseline in Debian

Orca 51.1 used Speech Dispatcher and eSpeak NG in a private GNOME
Wayland session. The monitor recorded PipeWire's null sink on VM 201
with four cores and a CPU limit of two. The trace matches each
target utterance to the first monitor span after its speech order.
All times below use the keyboard timestamp as their origin.
Versions and fixture checksums, CPU allocation,
and restored VM.

- Firefox File menu. Four measured Down Arrows per profile.
  Insert 53.16–68.06 ms and Caps Lock 49.45–72.00 ms.
  Insert and Caps Lock.
- VS Code with a 100,000-line file. Four measured Down Arrows per
  profile. Insert 58.74–81.86 ms and Caps Lock 43.41–86.17 ms.
  Insert and Caps Lock.
- VTE current line. One sample per profile. Insert 57.47 ms and
  Caps Lock 60.93 ms. Insert and Caps Lock.
- GTK window opened from its button. One sample per profile.
  Insert 204.79 ms and Caps Lock 185.44 ms.
  Insert and Caps Lock.
- GTK focus after ten seconds of monitor silence. One sample per
  profile. Insert 28.26 ms and Caps Lock 29.77 ms.
  Insert and Caps Lock.
- GTK table with 10,000 accessible row insertions. One sample per
  profile. Insert 673.87 ms and Caps Lock 459.87 ms.
  Insert and Caps Lock.

Orca's editor and terminal speech orders can include a newline
inside the quoted text. The first parser omitted those orders.
The corrected parser recovered both profiles from the same
monitor and keyboard recordings.

Chromium also passed in both readers after adding Route overview
ahead of the measured lines. Orca spoke Amber, Blue, Copper, and Dune
platform on the four measured arrows. Insert took 53.46–92.32 ms
and Caps Lock took 57.00–84.64 ms.
Orca Insert, Orca Caps Lock,
BlindText Insert, and BlindText Caps Lock.

These seven comparisons, the [GTK3 dialog](../2026-12-13-desktop-baselines/README.md#orca-focus-calls),
and the [milestone 1 captures](../2026-11-17-hito1-orca.md)
complete the Orca and eSpeak NG matrix for `f01.016`.
