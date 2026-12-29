# The reader loop in pieces against 1.08.19

Date: 2026-12-29. It checks that [decision 0136](../../decisiones/0136-the-reader-loop-is-taken-apart.md) does not make
the reader slower.

## Environment

- Debian 13 in a virtual machine with eight CPUs without a limit, on an Intel i5-1240P, eSpeak and a null sink. It is
  not the reference of the other series, which has four CPUs and a limit of two, so these figures are only good to
  compare the two readers with each other.
- Old: 1.08.19. New: commit 52024e81, with seven pieces in the application layer. The commits after it only change names,
  comments and four functions out of the path of a key.
- Three rounds, with the order of the readers changed in each one: 120 rows of a list, 240 letters at twelve per
  second, and 60 focuses of an application without a desktop.

## Results

p50, p95, p99 and maximum.

- List, from the key to the first sound, 360 samples, in ms. Old: 10.7, 22.7, 23.5, 23.6. New: 9.2, 22.8, 23.3, 23.8.
- Letter, from the key to the first sound, 720 samples, in ms. Old: 15.9, 25.0, 25.7, 26.0. New: 15.8, 25.0, 25.8,
  26.0.
- Focus, from its event to the order to the voice, 180 samples, in µs. Old: 28.6, 44.5, 52.5, 56.7. New: 27.4, 49.3,
  60.2, 63.6.
- Letter, from the text that the application wrote to the order to the voice, 720 samples, in µs. Old: 66.0, 118.7,
  167.8, 266.4. New: 68.7, 122.0, 189.1, 1978.4.

## Reading

- What the user waits is the same: the differences are smaller than one cycle of the audio, of about 21 ms here.
- The work of the reader itself with a letter is 2.7 µs longer in the median, and one letter of 720 took 2 ms. It is
  not known if that one was the reader or the machine. Neither reaches the first sound, whose maximum is equal.

## Repeat

- [compare-readers.sh](compare-readers.sh) runs the rounds, with a checkout, a new output folder and the two readers.
- [summarize.py](summarize.py) gives the figures of that folder.
