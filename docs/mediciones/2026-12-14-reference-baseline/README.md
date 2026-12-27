# Firefox and GTK3 reference baseline

Debian VM 201 ran on an Intel Core i5-1240P with four cores, a CPU
limit of two, and affinity 0–7. BlindText was built from `e7bec7e1`.
The guest exposed a PipeWire null sink. The saved measurements use
the monitor at that sink.
CPU allocation and run environment.

## Firefox heading jumps

BlindText and Orca both spoke Stations 01 through 12 with Insert
and Caps Lock. Orca reset to the start with Ctrl+Home after warm-up.
Each run measured its clock offset immediately before the first
heading key. The absolute drift through the 12 jumps was at most
10.21 µs. The analyzer counted browser calls between each heading
key and its first audible frame.

- BlindText with Insert had a median of 14.62 ms and a maximum of
  22.38 ms. All 12 windows had zero browser calls.
  Insert evidence.
- BlindText with Caps Lock had a median of 14.04 ms and a maximum of
  21.66 ms. All 12 windows had zero browser calls.
  Caps Lock evidence.
- Orca with Insert had a median of 214.57 ms and a maximum of
  223.46 ms. There were 2,473 browser calls in the 12 windows.
  Insert evidence.
- Orca with Caps Lock had a median of 213.69 ms and a maximum of
  225.75 ms. There were 2,453 browser calls in the 12 windows.
  Caps Lock evidence.

Reproduce the four runs using the existing
document-index harness
with Firefox as the browser and each reader and modifier. Use a new
output directory for each invocation. The Firefox result repeats
the behavior previously credited to `f21.046`.

## GTK3 dialog Tab series

The GTK3 dialog wraps from South gate to North gate and continues
to West gate. BlindText spoke the four expected button names and
closed with Insert and Caps Lock. Insert behavior
and Caps Lock behavior.

The measurement sends 1,024 virtual Tab presses at 1,600 ms
intervals. For each key the analyzer matches a named AT-SPI focus
and the first audible frame on the monitor in that key's window.
Repeated focus signals for the same object share one observation.
The analyzer requires 40 ms of quiet before the key and at least
1,000 complete windows. Its percentiles use nearest rank.

With the verification lock held on the reference allocation, run
the existing external benchmark from the repository root. Set
`binary` to the BlindText release and `output` to an empty directory.

```sh
scripts/measure-external-focus.sh --sujeto blindtext --escenario tab \
  --eventos 1024 --intervalo-teclas-ms 1600 --binario "$binary" \
  --salida "$output/tab" \
  --aplicacion 'python3 docs/reanudacion/2026-12-13/latency-scenarios/gtk3-dialog.py'
python3 -B docs/reanudacion/2026-12-14/latency-baseline/analyze-dialog-tab.py \
  "$PWD" "$output"
```

All 1,024 key windows matched. The unadjusted p50, p95 and p99
were 13.23, 22.44 and 23.23 ms. The maximum was 23.94 ms. The
measurement used the private PipeWire 1.6.11 runtime, as recorded
with the active graph in the capture. This series meets the sample
floor for the GTK3 Tab scenario in `f01.004`.
Raw traces and samples and VM restoration.

## Exploratory voice cutoff series

The GTK4 buttons changed focus every 1,200 ms. A separate timer sent
the letter A at the same nominal interval. The observed delay from
the previous focus to the key fell from 52–88 ms in the first
40 windows to 25–56 ms in the next 40. The key then reached the idle
interval or the next focus before the first audible frame. The
recording was stopped at 250 presses. The established analyzer
accepted 72 and reported 178 presses without speech in progress.

The 72 valid samples had an unadjusted p50 of 20.51 ms, p95 of
28.26 ms and p99 of 29.42 ms. A longer series needs to schedule
the key against the actual focus and verify that speech is playing.
Cutoff traces and CPU configuration.

## Reader CPU and memory

`scripts/measure-external-focus.sh` now records memory, GNOME Shell,
eSpeak NG and PipeWire versions in every run. It samples CPU ticks,
resident memory and peak resident memory for every process in the
reader's private session, at the start and end of the series. Orca's
Speech Dispatcher runs in the foreground inside that session, so its
workers are counted with Orca.

Both readers ran the same eight-key GTK3 dialog Tab series over
28 seconds, with eight vCPUs and 3 GiB of memory.

- BlindText, one process: 0.15 s of CPU, 39.9 MiB at peak.
- Orca alone: 0.19 s of CPU, 75.6 MiB at peak.
- Orca with Speech Dispatcher and its four modules: 0.44 s of CPU,
  124.3 MiB at peak.

The dialog spoke the expected sequence with Insert and with Caps Lock
as the reader key. This credits `f01.018`.
Samples.
