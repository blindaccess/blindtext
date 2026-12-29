# The reader against its previous version

Date: 2026-12-29. Machine: the Linux test machine, a virtual one with 8 processors and 3 GB, without a desktop.

`scripts/compare-with-previous.py PREVIOUS CURRENT`, which is a step of the gate since 1.08.22
([0138](../../decisiones/0138-speed-errors-and-closing-guides.md)). Both readers move the focus in the same false
application, in turns: three rounds of 60 changes for each one. Silent output, eSpeak NG.

1.08.21, from its package, against the tree of 1.08.22 before its version commit:

- From the event to the order for the voice, median: 31.0 µs before and 31.6 µs now.
- The same, 95th percentile: 53.1 µs before and 46.7 µs now.
- From the event to the first sound, median: 13.8 ms before and 14.1 ms now.
- The same, 95th percentile: 24.7 ms before and 24.8 ms now.

The differences are below the limits of the script, which are the ones between two rounds of one reader. So the ports of
the new structure cost nothing that this can see. Since then the script moves the focus 40 times in each round, to end in
about a minute.

## With a real key and a real GTK application

`compare-readers.sh` of [the reader loop in pieces](../2026-12-29-reader-loop-pieces/README.md), with the same machine and
both readers in turns. 1.08.21 first and 1.08.22 after it.

- List, from the key to the first sound, 360 samples: median 9.45 and 9.24 ms, 95th percentile 22.79 and 23.05 ms.
- Letter, from the key to the first sound, 720 samples: median 15.78 and 15.80 ms, 95th percentile 24.94 and 25.10 ms.
- Letter, the reader's own work, 720 samples: median 63.87 and 64.71 µs, 95th percentile 119.01 and 118.40 µs.
- Focus, the reader's own work, 180 samples: median 27.63 and 28.64 µs, 95th percentile 44.42 and 43.40 µs.

One sample of the list took 509.74 ms with 1.08.21 and none took more than 29.13 ms with 1.08.22. It is only one, so it
proves nothing.

What this does not tell: a computer with other work, and other voices than eSpeak NG.
