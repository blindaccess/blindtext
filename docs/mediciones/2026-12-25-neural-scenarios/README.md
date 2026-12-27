# The f01 scenarios with Daniela's own pace

Evidence for f12.040, repeated after decisions
[0130](../../decisiones/0130-daniela-measures-her-pace.md) and
[0131](../../decisiones/0131-long-texts-are-spoken-in-sentences.md). The
[first series](../2026-12-23-neural-scenarios/README.md) timed a start that was
almost silent, so its numbers are not the wait for the voice. These are.

## Environment

- VM 201 with four CPUs, a limit of two and affinity 0-7, on an i5-1240P, as in
  the first series. These are not numbers of a physical computer.
- Debian 13, ONNX Runtime 1.31.1, private GNOME Wayland session, virtual
  keyboard and a PipeWire null sink.
- Release reader with the code of 1.07.01, on the processor with two threads. One
  function was split after the build, without a change in behavior.
- The system did not grant priority to the reader's threads in this session.

## Result

From the key to the first audible sample, in milliseconds. Every key had an
answer.

The phrase is new, so Daniela synthesizes it after the key:

- Down in a GTK4 list (100 keys): p50 137, p95 157, p99 160.
- Down in a Firefox menu (100 keys): p50 139, p95 177, p99 217.
- Down in a VS Code file of 100,000 lines (100 keys): p50 138, p95 163, p99 282.

The phrase is ready, because it is the next line or one of the last phrases:

- Down in a long Chromium page (100 keys): p50 9, p95 18, p99 23. The first
  key, without a line prepared, took 152.
- Reading a terminal line (100 keys): p50 12, p95 20, p99 23.
- Character echo (100 keys): p50 13, p95 23, p99 24.
- Tab in a GTK3 dialog of four buttons (60 keys): p50 13, p95 22, p99 24.
- New window (40 keys): p50 51, p95 62, p99 218. It includes the time of the
  application to open the window.
- First sound after ten seconds of silence (40 keys): p50 16, p95 30, p99 110.
- Focus after a table adds 10,000 rows (40 keys): p50 345, p95 371, p99 568. It
  includes the time of the application to add the rows.

In the first series only the dialog had its phrases ready. Daniela now finishes
a phrase before the next key, so the reader has time to prepare the next line
and to keep the whole phrase. The sound around the key confirms it: in
Chromium there is digital silence before each key, and the phrase starts 2 to
16 ms after it and goes on without a pause.

Cut of the voice (100 keys): p50 16, p95 28, p99 29, to the last frame of the
old voice. The harness counts 75 keys. The other 25 fell in the silence of the
"t" of "botón", with which both test phrases start, and no voice followed them.

Daniela meets the navigation target of 60 ms at p95 when the phrase is ready.
She still does not meet it on the processor when the phrase is new.

## Repeat

Use the [harness of the first series](../2026-12-23-neural-scenarios/README.md#repeat).
The output folder needs a short path: VS Code opens a socket inside it, and with
a long one it does not start. The terminal scenario needs `libvte-2.91-0`.

Samples: list, Firefox, Chromium,
VS Code, terminal, window,
silence, table, cut, echo
and dialog.
