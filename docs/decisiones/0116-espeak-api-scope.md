# 0116. The eSpeak binding covers what the reader uses

Date: 2026-12-22. Points `f10.001` and `f10.022`.

## Context

`f10.001` asks for a binding to the API listed in
[reference 11](../referencia/11-voz-y-motores.md#espeak-ng). It stayed
partial because that list includes every public function, and the binding
loads 18. The reference also names the two uses that BlindText has for
the library: phonemes for the neural voices, and a fast fallback voice.

## Decision

The binding is complete for those uses:

- Life cycle: data path, start, error context, synchronous output, sample
  callback, sample rate and end.
- Voice: list, select by name, read the current one, and set and read the
  rate, pitch and volume.
- Speech: text, key names, characters and cancellation.
- Phonemes: text to phonemes, with the clause terminator when the
  library has it.

These functions stay out because nothing in the reader would call them:

- Playback and waiting (`IsPlaying`, `Synchronize`): the reader
  synthesizes in its own thread and plays through PipeWire.
- URI, phoneme and output callbacks, marks and phoneme traces: speech is
  tracked by samples.
- Punctuation lists: the reader's own dictionaries decide what is said.
- Voices by file or by properties: a voice is chosen from the list and
  then checked by its exact identity.
- Random seed, version information, and the voice and dictionary
  compilers: the distribution's data is used as installed.

The reader also sends the whole phrase to eSpeak and does not split off
the name (`f10.022`). The first sample already arrives at the same time
for one word and for a phrase of 414 characters
([measurement](../mediciones/2026-12-22-first-pcm-length/README.md)).
Splitting would only change the intonation of the phrase.

## Consequences

- A function joins the binding together with the code that needs it.
- This narrows `f10.001` from the whole header to the reader's uses.
