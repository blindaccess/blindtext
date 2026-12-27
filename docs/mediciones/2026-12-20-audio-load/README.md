# f09.034 CPU load and audio interruptions

The idle run reported zero underruns and zero late callbacks.
The loaded run reported three underruns and 393 late
callbacks. The zero-defect assertion failed. Keep f09.034 open.

Run [check-load.sh](check-load.sh) from the repository root with an
empty output directory after building the release reader. Use the
verification lock and nice level 19 for the script and all its children.
Each GTK focus series requests 60 events with the default settings.
The second series runs one bounded CPU loop per guest processor.
The diagnostic uses eSpeak and a private null sink. These are callback
counters, not a listening test or a count of distinct audible gaps.

The reference configuration limits four virtual CPUs
to two CPU equivalents. Restoration and cleanup
followed the failed check. Compare graph scheduling delays with
producer starvation separately before changing audio buffering.

## Driver and stream errors

Run [monitor.sh](monitor.sh) from the workspace root with an empty
output directory and an optional READER environment variable pointing
to a copy of the release binary. It reuses the original workload,
starting pw-top inside each private session before replacing the
wrapper with the reader. The reader PID stays available for linking.
The exit status was 1 because the loaded series failed.

VM 201 ran with four cores, a two-CPU cap and affinity 0-7.
Both graphs had 24 running samples after the initial snapshot.
The null sink ran at 1,024 frames and 48 kHz. The reader requested
256 frames. The ERR column is cumulative per node.

- Idle graph ended at zero errors on both
  nodes. The reader counted no late calls or underruns.
- Loaded graph reached 89 errors on the sink
  and 299 on the reader stream. The reader
  counted 394 late calls and 16 underruns.

The graph samples cover only part of the 60-event series. Do not add
the two node counters or equate them with audible interruptions.
[Consumption](../../../crates/infrastructure_audio/src/audio_stream/consumption.rs)
counts an interval over 1.5 periods as late and counts silence while
a phrase still has pending samples separately. Graph errors occurred
alongside starvation. The run cannot attribute each gap to a cause.

Release cleanup and VM restoration
are complete. The gate
covered the same production sources. The focus diagnostic itself does
not consume reader shortcuts. No credit for f09.034.
