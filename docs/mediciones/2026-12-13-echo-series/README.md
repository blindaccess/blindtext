# Character echo reference series

The BlindText release build from `925baa7c` ran its `hablar-foco`
diagnostic with confirmed character echo and eSpeak. A private GNOME
Wayland session focused a GTK4 entry. Mutter sent 1,280 letters at
83 ms intervals. The keyboard and PipeWire monitor used the same
monotonic clock. The VM ran on an Intel Core i5-1240P with four
cores, a CPU limit of two, and affinity 0–7. The null sink was the
only audio output in the session.
Allocation, versions and reader hash,
and PipeWire settings.

The external analyzer matched all 1,280 letters to the recorded PCM
using the existing eSpeak correlation. It accepted every key and
took the nearest-rank percentiles of the unadjusted key-to-audio
intervals.

- p50 15.70 ms
- p95 26.85 ms
- p99 28.19 ms
- Maximum 29.58 ms

The reader's internal diagnostic also reported 1,280 complete echo
chains. It reported 259 lost marks across its rings, so the external
monitor is the source of the reference percentiles.
External result, 1,280 samples,
keys,
audio segments, PCM checksum,
and echo marks.

Run from the project root on the reference VM with the verification
lock held. Set `prefix` to a path within an empty output directory
and `binary` to the release build.

```sh
scripts/measure-external-focus.sh --sujeto blindtext --escenario eco \
  --eventos 1280 --tecleo-ms 83 --opciones '--eco confirmado' \
  --binario "$binary" --salida "$prefix"
python3 -B scripts/analyze-external-measurement.py --json --escenario eco \
  --maximo 1280 --correlacion blindtext=es-419 "blindtext=$prefix"
```

The echo series meets the sample requirement for this scenario.
`f01.004` remains partial until the other scenarios have their own
1,000-sample series.

The full reader also confirmed typed characters in a GTK4 text
session at eight cores. Both profiles spoke the inserted `a` and `c`
and exited successfully.
Insert speech and Caps Lock speech.

## Character echo at the planned cadence

A separate run sent 1,024 letters at the 667 ms interval from
`f01.006` on the reference VM allocation. All 1,024 letters had a
distinct monitor span before the next key. The unadjusted
nearest-rank p50, p95, and p99 were 12.88, 22.55, and 23.27 ms. The
maximum was 27.32 ms.
Keys, monitor spans, samples, and environment.

The slow and fast echo scenarios now each have at least 1,000
samples. The other baseline scenarios still need full series for
`f01.004`.
