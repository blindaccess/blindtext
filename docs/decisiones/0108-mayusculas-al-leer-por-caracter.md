# 0108. Capital letters when reading by character

Date: 2026-12-15. Point `f15.014`.

## Context

The plan asks for three options to mark capital letters: nothing, a
tone, or a sound. The domain profile already had a `StyleUppercase`
type, but the reader never read it and no preference set it.

## Decision

- A new preference, `capitals` (old name `mayusculas`), takes `nada`,
  `tono` or `palabra`. The default is `nada`.
- `tono` plays a short 1,500 Hz tone, 80 ms long, from the reader's own
  sound bank. It plays before the letter, as the first sound of the
  next order, like the web mode tone.
- `palabra` speaks "mayúscula" (or "capital" in English) before the
  letter. The plan's "sound" option is the tone itself, so the third
  option is the spoken word, which reads well with any voice.
- The marking applies when the reader speaks a single character after
  a cursor move by character. Since 2026-12-25 it also applies when the
  flat review reads a character. Typing echo is unchanged for now.

## Consequences

- The tone adds 80 ms before a capital letter, and only for users who
  pick it.
- `StyleUppercase::Sound` became `StyleUppercase::Word`.
