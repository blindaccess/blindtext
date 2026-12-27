# First audio by voice quality

Partial evidence for f12.042 and f12.044, taken in VM 201 (Debian 13, four
CPUs on performance cores of an i5-1240P, limited to two) with ONNX Runtime
1.31.1 and `piper_benchmark`. Another job used other cores of the host.

- high: `es_AR-daniela-high`.
- medium: `es_MX-ald-medium`.
- low: `es_ES-mls_10246-low`, 16 kHz, CC BY 4.0, SHA-256 `3f9d76d2…`.

Each series has 34 repetitions of 4, 27 and 102 phonemes. The time goes
from the order to the first PCM in memory. The target for focus to first
neural audio is 60 ms at p95.

## First chunk of the decoder

The first chunk has 2 frames, as in the reader, or 10. Short, middle and
long phrase:

- high, 2 frames, two runs: p95 77 and 80, 90 and 92, 140 and 140 ms.
- high, 10 frames, two runs: p95 120 and 101, 136 and 117, 180 and 157 ms.
- medium, 2 frames, two runs: p95 16 and 16, 30 and 31, 71 and 75 ms.
- medium, 10 frames: p95 18, 31 and 75 ms.
- low, 2 frames, two runs: p95 35 and 32, 75 and 75, 101 and 86 ms.
- low, 10 frames: p95 34, 90 and 104 ms.

Medians, p99 and pace are in the summary, made by
[summarize.py](summarize.py). With 34 values p99 is the maximum.

- Two frames is the right first chunk for the high voice.
- The high voice misses the target even for a letter.
- The medium voice meets it for letters and names, not for long phrases.
- The low voice is slower to start than the medium one, so it has no use.

f12.042 stays open: the reader must use a medium voice for navigation, and
today it only loads files with the names of Daniela.

## Rest between phrases

High voice, 2 frames, 34 repetitions per phrase.

- After 1 s: p95 79, 88 and 133 ms.
- After 10 s: p95 108, 125 and 183 ms. The medians are equal to those
  after 1 s.

The tail grows after 10 s in this single run. f12.044 stays open: it needs
the series after 60 s, a repetition, and the energy cost of a heartbeat.
