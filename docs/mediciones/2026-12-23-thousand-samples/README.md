# A thousand samples of each scenario

Dates: 2026-12-23 and 2026-12-24. Point `f01.004`: p50, p95 and p99 of each
scenario of f01 with at least a thousand repetitions.

## Environment

- VM 201 with four CPUs, a limit of two and affinity 0-7, on an i5-1240P.
- Debian 13, private GNOME Wayland session, virtual keyboard and a PipeWire
  null sink.
- Release reader with eSpeak and its default settings. Terminal, window,
  silence and table with 1.04.03. List, Firefox and Chromium with 1.04.04,
  which corrects three faults
  that their first series found. VS Code with commit `dbf9536d`, which
  corrects another one.
- The system did not grant priority to the reader's threads.

## Results

Milliseconds from the key to the first audible frame: p50, p95, p99 and
maximum, with 1,024 keys in each scenario. Every key had an answer.

- List in GTK4: 9.5, 22.9, 23.5, 26.1. Samples.
- Menu item in Firefox: 27.6, 41.4, 42.2, 51.2. Samples.
- Line of a page in Chromium: 16.2, 22.4, 23.1, 32.3.
  Samples.
- Line of a file of 100,000 lines in VS Code: 36.8, 48.0, 52.8, 92.0.
  Samples. The first series, with 1.04.04, left 2 keys
  without an answer.
- Terminal line: 8.8, 21.9, 22.7, 23.0. Samples.
- New window: 47.7, 62.5, 63.4, 65.0. Samples.
- First sound after ten seconds of silence: 9.4, 22.3, 23.4, 25.2.
  Samples.
- Focus after a table adds 10,000 rows: 336.4, 363.7, 384.0, 432.0. It
  includes the time of the application to add them.
  Samples.

Measured before, on the same allocation:

- Character echo: 12.9, 22.6, 23.3, 27.3, and 15.7, 26.9, 28.2, 29.6 with
  1,280 letters at twelve per second. [Series](../2026-12-13-echo-series/README.md).
- Tab in a GTK3 dialog: 13.2, 22.4, 23.2, 23.9.
  [Series](../2026-12-14-reference-baseline/README.md#gtk3-dialog-tab-series).

The cut of the voice has its 1,024 samples on the
[physical laptop](../2026-12-23-physical-series/README.md): 20, 24, 25 and
36. In the machine the meter lost most of the cuts, because it needs voice
sounding at the exact moment of the key.

## Limits

These numbers are of a virtual machine with a null sink. The physical laptop
gives the ones with real sound. The names are short: the length of a phrase
does not change its first sound, as
[another series](../2026-12-22-first-pcm-length/README.md) shows.

## Repeat

- [measure-scenario.sh](measure-scenario.sh) runs one scenario in a private
  session, with eSpeak or Daniela, and an empty output folder of short name.
- [repeat-key.py](repeat-key.py) repeats one key at the pace of the reader:
  it waits for the answer, cuts the voice and waits for silence.
- [summarize.py](summarize.py) gives the percentiles and checks that no
  numbered line was skipped.
