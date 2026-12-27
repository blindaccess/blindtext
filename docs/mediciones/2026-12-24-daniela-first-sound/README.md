# When Daniela's voice starts

Date: 2026-12-24.
[Decision 0130](../../decisiones/0130-daniela-measures-her-pace.md).

## Defect

Her first segment had two frames, 23 ms of near silence. The next one took
from 210 to 250 ms more, so the reader counted a first audio that nobody could
hear, and then went quiet. In a short word the pause came after the first
sound. At high speed the audio also ran out between segments, 425 ms in all
in a phrase of two seconds.

## Method

Phrases of 0.4, 1.4 and 4.3 seconds, ten times each, Daniela High with her
decoder in two dimensions and ONNX Runtime 1.31.1. The times go from the
phonemes to the first frame above -50 dBFS, and count the silence that a
listener would notice after it. Median, with the maximum when it matters.

- Before: revision `bf2957a7` with [these times](instrument-before.py).
- Processor: VM 201 on the i5-1240P, eight CPUs without a limit and two
  threads. [Series](processor.sh).
- Card: the Iris Xe of the same machine, in a container with the same cores
  ([environment](../2026-12-24-iris-xe/README.md)). [Series](card.sh).
- Data and [summary](summarize.py).

## Milliseconds until the voice

- Processor, before: 59 with a pause of 70 inside the word, 314 and 338.
- Processor, before, reading with the mixed voice: 81, 126 and 159, with
  pauses of up to 8 ms.
- Processor, now: 92, 100 and 134, without pauses.
- Processor, now, at 375 words per minute: 100, 128 and 159, without pauses.
- Card, before: 26, 72 and 106.
- Card, now: 27, 38 and 74, without pauses, also at 375 words per minute.

With four programs that never leave the processor:

- Processor, before: 91 with a pause of 122, 472 and 523, with a pause of 328
  in one phrase.
- Processor, now: 155, 190 and 252, without pauses.
- Card, before: 32, 84 and 136.
- Card, now: 32, 49 and 102, without pauses.

Four threads would give 70, 76 and 102 on the processor at rest. The reader
keeps two, because nobody has measured four with other work.

## The reader

speed.sh records the
reader in VM 201. Milliseconds of sound of a long phrase, and the exact
silence inside it, before and now:

- 175 words per minute: 3,430 with 253, and 3,430 without silence.
- 275: 2,380, and 2,255 with 32.
- 375: 2,060 with 425, and 1,615 with 20.
- 450: 1,885 with 496, and 1,365 with 17.

## Margin

Each segment carries frames of its neighbours so that it sounds like the
whole phrase. [Difference with it](margin-probe.rs), in decibels below the
voice, for margins of 10, 12, 13 and 16 frames:

- Daniela High: 32, 95, 127 and 127.
- `es_MX-ald-medium`: 120, 127, 127 and 127.
- `es_ES-mls_10246-low`: 118, 122, 122 and 122.

The reader now uses 13 instead of 16.

## Limits

- Above 175 words per minute one silence of 17 to 32 ms remained near the
  start of the phrase, because of the shortening of the audio. It is gone since
  [the next day](../2026-12-25-long-texts/README.md).
- The user listened to the new pace on 2026-12-25 and approved it.
