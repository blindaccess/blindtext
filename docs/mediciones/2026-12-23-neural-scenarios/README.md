# The f01 scenarios with the neural voice

Evidence for f12.040. It covers the scenarios f01.005 to f01.015 with
Daniela High (`es_AR-daniela-high`, two threads) and the reader's default
settings.

## Environment

- VM 201 with four CPUs, a limit of two and affinity 0-7, on an i5-1240P.
  These are not numbers of a physical computer: f01.033 repeats them there.
- Debian 13, ONNX Runtime 1.31.1, private GNOME Wayland session, virtual
  keyboard and a PipeWire null sink.
- Release reader with the sources of 1.04.00. Firefox was measured again
  after the fix described below.
- The system did not grant priority to the reader's threads in this session.

## Result

From the key to the first sample that is not zero, in milliseconds.

**The voice was heard later.** In this version the first 23 ms of a
synthesized phrase were almost silent, and a pause of 210 to 250 ms came after
them. The series counted that start, so its numbers are not the wait for the
voice. [Decision 0130](../../decisiones/0130-daniela-measures-her-pace.md)
removed both. The engine is
[measured again](../2026-12-24-daniela-first-sound/README.md), and
[so are these scenarios](../2026-12-25-neural-scenarios/README.md).

- Cut of the voice (100 keys): p50 18, p95 27, p99 28. To the last frame of
  the old voice.
- Character echo (100 keys): p50 80, p95 93, p99 98.
- Down in a GTK4 list (100 keys): p50 115, p95 132, p99 161.
- Tab in a GTK3 dialog of four buttons (60 keys): p50 12, p95 22, p99 92.
  The reader keeps the audio of the last four phrases, so only the first
  round is synthesized.
- Down in a Firefox menu (100 keys): p50 115, p95 172, p99 244.
- Down in a long Chromium page (100 keys): p50 92, p95 99, p99 102.
- Down in a VS Code file of 100,000 lines (100 keys): p50 114, p95 137,
  p99 222.
- Reading a terminal line (100 keys): p50 81, p95 97, p99 101.
- New window (40 keys): p50 155, p95 178, p99 185.
- First sound after ten seconds of silence (40 keys): p50 92, p95 99,
  p99 102.
- Focus after a table adds 10,000 rows (40 keys): p50 571, p95 596,
  p99 614. It includes the time of the application to add the rows.

Every key had an answer. With 40 to 100 keys, p99 is the slowest sample or
the one before it.

Daniela does not reach the navigation target of 60 ms at p95 when it has to
synthesize the phrase. The mixed voice, where eSpeak navigates and Daniela
reads, stays as the recommendation of the installer.

## Defect found

The first Firefox series had five keys without sound: the menu items with
an ellipsis, such as "Print…". Daniela dropped any phrase with an ellipsis.
[Decision 0123](../../decisiones/0123-every-clause-ending-has-a-mark.md)
fixes it, and the series published here has the 100 answers.

## Repeat

Use the [repeated key harness](../2026-12-23-thousand-samples/measure-scenario.sh)
with one empty output folder for each scenario. It checks that the reader
loaded Daniela: without that check, a missing file leaves eSpeak speaking and
the numbers look excellent.

```sh
docs/mediciones/2026-12-23-thousand-samples/measure-scenario.sh \
  "$checkout" "$output" "$binary" chromium 100 daniela
```

The cut, the echo and the dialog use `scripts/measure-external-focus.sh`
with `--opciones "--voz daniela --onnxruntime LIBRARY --voces VOICE"`.

Samples: list, Firefox, Chromium,
VS Code, terminal, window,
silence, table, cut, echo
and dialog.
