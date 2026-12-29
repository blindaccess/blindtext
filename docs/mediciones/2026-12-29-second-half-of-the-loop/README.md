# More pieces of the reader loop against 1.08.20

Date: 2026-12-29. It checks again that [decision 0136](../../decisiones/0136-the-reader-loop-is-taken-apart.md) does not
make the reader slower, with the pieces and the corrections of 1.08.21.

## Environment

- The machine, the rounds and the scripts of [the first comparison](../2026-12-29-reader-loop-pieces/README.md). These
  figures are only good to compare the two readers with each other.
- Old: 1.08.20. New: commit 3c2aafaf, whose code is the one of 1.08.21.

## Results

p50, p95, p99 and maximum.

- List, from the key to the first sound, 360 samples, in ms. Old: 9.6, 22.9, 23.6, 25.8. New: 10.3, 22.8, 23.4, 23.8.
- Letter, from the key to the first sound, 720 samples, in ms. Old: 15.9, 25.2, 25.8, 26.1. New: 15.8, 25.3, 25.8,
  26.1.
- Focus, from its event to the order to the voice, 180 samples, in µs. Old: 27.9, 43.8, 54.8, 136.3. New: 30.3, 43.8,
  57.2, 74.8.
- Letter, from the text that the application wrote to the order to the voice, 720 samples, in µs. Old: 63.2, 119.4,
  149.6, 375.9. New: 67.2, 120.5, 152.3, 5526.9.

## Reading

- What the user waits is the same: the differences are smaller than one cycle of the audio, of about 21 ms here.
- The work of the reader itself is 2 to 4 µs longer in the median.
- One letter of 720 took 5.5 ms, and in the first comparison another one took 2 ms, both with the new reader. Its cause
  is not known. It did not reach the first sound, but it has to be looked at if it comes again.
