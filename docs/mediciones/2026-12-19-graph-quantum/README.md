# Keep the PipeWire quantum negotiable

BlindText should keep requesting latency through [node.latency](../../../crates/ffi_pipewire/src/linux/output_result.rs).
Do not set node.force-quantum on the reader stream. The forced value
changes the shared driver cycle even for an unrelated client that
continues to request 1,024 frames. On a modest laptop that tightens
the processing deadline of other clients in the graph.

## Private graph comparison

From the repository root run `bash docs/mediciones/2026-12-19-graph-quantum/quantum.sh`
under the verification lock. The [script](quantum.sh) starts a private
PipeWire server and WirePlumber. One playback stream stays connected
to the null sink. A second requests each quantum first by latency
alone and then with the matching force property. The unrelated
stream retains its 1,024-frame request at 48 kHz.

The driver samples on Debian VM 201
showed a baseline of 1,024 frames and the same value for all three
ordinary requests. With the force property the driver ran at 64, 128
and 256 frames respectively. Each disconnect restored 1,024 frames.
At 48 kHz the cycle changed from 21.33 ms to 1.33, 2.67 and 5.33 ms.
This measures scheduling in this graph. It gives no physical latency,
CPU or dropout estimate. Other devices may negotiate different values.

The restored configuration has eight CPUs and no quota.

The Insert and Caps Lock
controls passed on the restored machine. The gate passed
all eight steps. Its manifest matched 1,315 local sources.
Cargo cleanup removed target.
