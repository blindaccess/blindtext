# The f01 scenarios on a physical laptop

Dates: 2026-12-23 and 2026-12-24. Points `f01.033` and `f01.034`. They also
give `f01.004` its samples with real sound.

## Environment

- HP laptop with a Core 2 Duo T5670, two cores, and an AD1981 analog codec.
- Debian 13 with GNOME, kernel 6.12.122, PipeWire 1.4.2.
- `schedutil` governor, idle states C1 and C2.
- The generic build of BlindText 1.04.02 plus the changes of 1.04.03. The
  output was at 4 % of volume, which does not change the monitor.

## Method

[series.py](series.py) sends each key from a virtual keyboard to the live
session and times the first voice sample on the sink monitor.
[all-series.sh](all-series.sh) runs Mateo and then eSpeak, and
[espeak-series.sh](espeak-series.sh) is the second part, started again after
a fault of [list.py](list.py): it reused a window that was already open. The
other programs are those of
the latency scenarios.

## Results with eSpeak

Milliseconds from the key: p50, p95, p99 and maximum, 1,024 samples each.

- Letter echo: 16, 22, 26, 27.
- Control to silence: 20, 24, 25, 36.
- List row: 28, 38, 45, 57.
- Terminal line: 16, 18, 20, 27.
- New window: 111, 117, 133, 155.
- Firefox menu: 31, 43, 63, 768.
- Chromium line: 15, 20, 21, 28.
- VS Code line: 85, 142, 158, 170, with 61 lines without an answer.
- After 12 s of silence: 18, 26, 27, 27. Only 42 samples.

No other scenario lost an answer. The maximum in Firefox is one of its first
samples.

## Results with Mateo

200 samples each, and 696 in Firefox, without losses.

- List row: 73, 77, 90, 94.
- New window: 152, 163, 187, 195.
- Firefox menu: 76, 97, 122, 828.
- Chromium line: 55, 65, 78, 86.
- VS Code line: 157, 180, 202, 255.

## Lines without an answer in VS Code

The silences are not spread by chance. None happened in the first 259 lines
of the file, and they became frequent towards line 700. After returning to
the start of the file there were none for 150 lines, and then they came
back. They gather where VS Code was slowest to answer: its text came after
the deadline of the reader, which threw it away. This was
corrected on
2026-12-24. It has not been measured again on this laptop.

## Latency outside the reader (f01.034)

- Effective quantum: 256 frames at 48 kHz, 5.3 ms, seen in `pw-top` with the
  reader speaking. The reader asks for 256.
- `pw_stream_get_time_n`: a delay of 256 frames in three readings, 5.3 ms,
  with 31 or 32 frames buffered and none queued.
- The device is analog and direct. Its own delay at this quantum was 7.9 ms
  at p50 and 10.3 at p95, and the converter adds about 1.8 ms.
  [Measurement](../2026-12-22-physical-laptop/README.md).

USB, HDMI and Bluetooth outputs were not measured.

## Memory

With eSpeak the reader went from 52 to 86 MB during the letters and stayed
there. It grew with each new application, up to 110 MB after VS Code, and
did not grow during the terminal or Firefox series.
Record: time, kB, scenario and row.

## Limits

- The table of 10,000 rows failed to start with eSpeak, by a permission of
  the test folder. A short trial with Mateo gave about 1.5 s.
- The rest series was stopped early to turn off the laptop.
