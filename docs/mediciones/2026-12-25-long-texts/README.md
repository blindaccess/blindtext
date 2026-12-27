# Long texts and fast speech with Daniela

Date: 2026-12-25.
[Decision 0131](../../decisiones/0131-long-texts-are-spoken-in-sentences.md)
and [decision 0130](../../decisiones/0130-daniela-measures-her-pace.md).

## Method

- VM 201 on the i5-1240P, eight CPUs without a limit and two threads. Daniela
  High with her decoder in two dimensions and ONNX Runtime 1.31.1.
- [long-text.rs](long-text.rs) runs as an example of `infrastructure_speech`.
  It counts from the order to the first audio, and the silence that a
  listener would notice between one part and the next.
- Before: version 1.07.00. Data.

## Milliseconds until the voice

Median of three, before and now, by the length of the text:

- 62 bytes, one sentence: 147 and 145.
- 299: 306 and 146.
- 887: 1,111 and 148.
- 1,770: 3,383 and 145.
- 3,239: rejected, and 147.
- 1,896 without any punctuation: the system killed the program for lack of
  memory (log), and 373.
- 2,006 of numbers in a row: failed, and 401.

The most memory that the program used was 2,041 MB with 1,770 bytes. Now it is
352 MB, and 430 with the last two texts.

## A key while she prepares a text

Milliseconds until the voice of the next phrase, before and now:

- While she prepares a sentence: 157 and 105.
- While she prepares 900 letters: 1,142 and 108.

## At 375 words per minute

Shortening the audio keeps part of it until more arrives. The first segment
did not count it, so a silence of 29 to 52 ms was left inside each phrase.

- Phrases of 27 and 62 bytes, median of fourteen: from 139 and 155 ms until
  the voice to 158 and 175.
- Silence inside them: from 52 and 29 ms to none.
- The start and the silence together, which delay the rest of the phrase:
  from 191 and 184 ms to 158 and 175.
- 299 and 887 bytes: from 326 and 1,065 ms until the voice to 163 and 189, and
  from 30 ms of silence to none.

Rubber Band takes one step per call, of 42 to 170 samples, and it received
256. The rest waited inside. With slices of 32 it keeps from 25 to 50 per
cent less (samples), and the voice starts 9 ms sooner
(eight alternate series).

## The reader

speed.sh records the
reader. At 175, 275, 375 and 450 words per minute no recording has a silence
inside (data). The day before, 32, 20 and 17 ms were
left at the last three.

## On the Iris Xe card

In the container of the [card's measurement](../2026-12-24-iris-xe/README.md)
(data):

- Any text with sentences, of 62 to 3,239 bytes: 90 to 92 ms until the voice.
- 1,896 bytes without punctuation: 322. 2,006 of numbers in a row: 346.
- The phrase after a cut: 37, whatever she was preparing.
- No silence inside, and up to 481 MB.
- At 375 words per minute: 37 to 42 ms with 27 bytes, and 50 to 55 with 62,
  299 and 887 (data).

## Rubber Band 4

Ubuntu 26.04, Fedora and Arch Linux bring version 4, with another library
name. Compiled from its source in the VM, and with version 2 out of sight, it
passes the same tests of the change of speed.

## Limits

- The user listened to a paragraph of five sentences on 2026-12-25, at 175 and
  at 375 words per minute, and approved the pauses. Longer texts have only been
  measured.
- The probe reads the audio as soon as it arrives. The sound card adds its own
  time.
