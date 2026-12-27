# 0131. Daniela speaks long texts in sentences

Date: 2026-12-25.

## Context

Her encoder takes a whole text at once, and nothing sounds until it ends. Its
time and its memory grow faster than the text. A page of 1,800 letters waited
3.4 seconds and used 2 GB, and one of 1,900 without punctuation made the
system kill the program. Longer texts were rejected. A new key also waited
for the encoder, because only the decoder could be stopped.

## Decision

- The engine divides the phonemes of a text into sentences and speaks them in
  order. For the reader it is still one announcement, with one start.
- Short sentences stay together. A first sentence of more than 256 bytes of
  phonemes starts with its first clauses. No piece has more than 512 bytes.
- A cut stops the encoder too.
- Daniela accepts texts of 4,096 bytes, as eSpeak does, also in the mixed
  voice. She says up to 16 KB of their phonemes, more than ten minutes.
- Phrases of more than 160 bytes are not prepared in advance, because their
  audio has no place to wait.

## Consequences

- A long text starts as soon as a short one, and the memory has a limit
  ([measurement](../mediciones/2026-12-25-long-texts/README.md)).
- Usual phrases do not change.
- The intonation of a sentence no longer depends on its neighbours. On
  2026-12-25 the user listened to a paragraph of five sentences, at 175 and at
  375 words per minute, and approved the pauses between them.
