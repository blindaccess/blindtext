# Audio and voices on a physical laptop

First measurements outside the VM. This HP laptop is the physical x86_64
machine with direct analog audio for the final measurements (f00.029):

- Core 2 Duo T5670, two cores, no AVX or SSE4, 2.9 GB of memory.
- Analog Devices AD1981 codec, Debian 13, kernel 6.12.121, PipeWire 1.4.2.
- `schedutil` governor, idle states C1 (1 µs) and C2 (17 µs).

It is a slow machine, so it is a lower bound. It says nothing about AVX2
or hybrid processors. BlindText 1.03.45 (generic build) ran as the session
reader with RHVoice Mateo unless a section says otherwise.

## Waking the suspended output (f01.022)

The reader was stopped, because it keeps the output awake. [Script](wake.py).

- From starting the player to the signal, 24 starts each: p50 79.2 ms and
  p95 89.4 suspended, p50 76.4 ms and p95 81.6 awake.
- Waking adds 2.8 ms of median and 7.8 ms at p95. Most of the total is the
  start of the `pw-cat` process, the same in both cases.
- In this series the capture kept the codec powered. With the codec asleep
  too, the device started at p50 64.8 ms in 7 starts, against 57.1 ms in 24
  with the codec powered. [Script](cold.py).

## Converter (f01.023)

The codec can feed its output mixer to its own input (node 0x15, input 3),
so no cable or microphone is needed. Each run measured 41 pulses from the
sink monitor to the captured signal. [Script](loop.py).

- 64 frames: p50 162 frames, 3.4 ms. An earlier run gave 242.
- 128 frames: p50 241 frames, 5.0 ms. An earlier run gave 273.
- 256 frames: p50 385 frames, 8.0 ms. An earlier run gave 388.
- Control with an unconnected input: 0 of 41 pulses detected.

The total includes the output and input buffers. Extrapolating the second
run to a zero quantum leaves about 88 frames, 1.8 ms, for the converters
and the fixed buffers. That is an estimate. The script restores the input.

## Key to voice (part of f01.033)

A virtual keyboard sent the keys to the live session. Each value goes from
the key to the first voice sample on the sink monitor. The device adds its
own delay after that. [Script](reader.py) and [window](app.py).

- List row, eSpeak: p50 42.9 and 55.3 ms, p95 59.0 and 87.7, 40 keys each.
- List row, Mateo: p50 73.1 ms, p95 80.2, 40 keys.
- Letter echo, eSpeak: p50 16.9 ms, p95 23.0, 80 keys.
- Letter echo, Mateo: p50 71.2 ms, p95 81.1, 80 keys.
- Control to silence: p50 18.1 ms with eSpeak and 18.4 with Mateo, 15 and
  14 cuts.

The two eSpeak list series differ by 12 ms of median, and the cause was
not studied. f01.033 stays open: the browser scenarios and the thousand
repetitions of f01.004 were not repeated here.

## Quantum (f09.022)

A silent stream held each quantum. Errors are the new ones that `pw-top`
counted, on the sink and on the reader.

- Four minutes, idle: 64 frames, 1 and 4. 128 frames, 1 and 0. 256 frames,
  none. [Script](long.py).
- Twelve seconds with two CPU loops: 64 frames, none. 128 frames, 1 and 0.
  256 frames, none. [Script](load.py).

The reader keeps 256, the only size without errors. The device delay at
256 was 380 frames at p50 and 496 at p95, 7.9 and 10.3 ms.

A first attempt at ten minutes failed by a script timeout and gave no data.

## CPU idle states (f09.033)

A real-time timer woke every 5.33 ms, 2,800 times per mode in ABBA order.
[Script](dma.py).

- Speaking, normal: p50 61.4 µs, p99 82.0 µs, 88 % of the time in C2.
- Speaking, `/dev/cpu_dma_latency` at zero: p50 18.3 µs, p99 50.3 µs.
- Silent, normal: p50 60.7 µs, p99 66.8 µs, 97 % in C2.
- Silent, at zero: p50 17.0 µs, p99 26.0 µs.

The gain is 43 µs, under 1 % of a 256-frame cycle. It needs root and keeps
the CPU out of its idle state, so the reader does not use it. A processor
with deeper states could gain more. The energy cost was not measured: this
laptop has no battery.

## Memory

`smaps_rollup` of the reader, as PSS. [Script](ram.sh).

- eSpeak: 46 to 73 MB in the first two minutes.
- Mateo: 64 to 71 MB in the first minute and 83 MB after 11 and 12 minutes.
- Piper medium: 287 MB after one minute.

- Mateo, list and typing for 31 minutes: 65 to 101.7 MB, reached after
  about 10 minutes and unchanged for the last 19. In Firefox, 102.5 MB
  after 4.6 minutes.
- RHVoice alone: 16.0 MB, constant for 164 phrases.

Memory settled in that half hour. Longer sessions were not measured.

## Neural voices

ONNX Runtime 1.31.1 runs on this processor. Pace is synthesis time over
audio length, with the reader's segment profile, two threads and no rest.

- `es_MX-ald-medium`, three runs: first audio 156, 355 and 935 ms for 4,
  27 and 102 phonemes, pace 0.63 to 0.69. Data.
- `es_AR-daniela-high`, one run: 893, 1,035 and 1,582 ms, pace 5.8 to 6.3.
  Data.

Daniela cannot keep up here. Inside the reader the medium voice took 1.0 s
of median for a list row (5 keys, one more without sound) and 0.4 s for a
letter (20 keys). The user listened to it and said it sounded good.

The reader rejected that voice because its file says `PhonemeType.ESPEAK`.
It now accepts both names. The voice ran with a corrected copy, under the
file names of Daniela, which are still fixed in the reader.

## Reader check

Reader+F12 spoke the time and Tab spoke the next control. The user
confirmed both by ear.

The pulses of `loop.py` and `wake.py` are audible and `wake.py` stops the
reader. Tell the user before running them.

## Not measured

f01.034: only the analog output exists here. HDMI, USB and Bluetooth
devices were not connected.
