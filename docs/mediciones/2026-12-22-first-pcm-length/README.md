# First PCM and the length of the phrase (f10.022)

The point asked to synthesize the name first so that the first audio does
not depend on the length of the text. It already does not depend on it.

The [first PCM probe](../2026-12-14-first-pcm-speed/README.md) now reads
its phrase from `BLINDTEXT_FIRST_PCM_PHRASE`. It measures from the speech
order to the first nonzero sample in the PipeWire callback, on a null
sink. Each text has two processes with twenty measured orders, at 450
words per minute.

- One word, 7 characters: p50 20.73 and 21.03 ms, p99 21.46 and
  21.34 ms. Summary.
- A focus phrase, 54 characters: p50 20.64 and 20.63 ms, p99 21.49 and
  21.19 ms. Summary.
- One sentence without pauses, 414 characters: p50 20.78 and 20.60 ms,
  p99 21.32 and 21.25 ms. Summary.

The long sentence takes 10 seconds to speak and the word 0.24. eSpeak
itself needs about 0.05 ms for its first sample
([bench of 2026-12-02](../2026-12-02-nombre-espeak/README.md)), so almost
all of the 20 ms is the audio path.

VM 201 was at the reference allocation: `cores: 4`, `cpulimit: 2`,
`affinity: 0-7`. The release probe has sha256 `8378acd1665b74ad…`.
[Script](measure.sh).
