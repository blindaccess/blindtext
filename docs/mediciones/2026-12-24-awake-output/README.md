# Cost of keeping the output awake

Date: 2026-12-24. Point `f09.016`.

The reader keeps its PipeWire stream running between phrases, so that the
first sound does not wait for the output. This is what the silence costs.

## Environment

- Proxmox host with an i5-1240P and kernel 7.0.14-36-pve. Its other
  containers stayed on.
- VM 201 with four CPUs and a limit of two. Debian 13, PipeWire 1.4.2 and a
  null sink at 48 kHz with 256 frames.
- Release reader of commit `dbf9536d` with eSpeak, without speaking. It
  processes 187 blocks of silence each second.

## Method

[inside.sh](inside.sh) starts the reader in a private session, and breaks and
restores its links to the sink. Without links the sink stops and the reader
processes no audio. Each pair changes the order of both states.
[host.sh](host.sh) samples the energy counters of the processor every half
second. [analyze.py](analyze.py) leaves out the start of each state, takes
the median of its samples and compares each pair.

The median was chosen after the first analysis. With the mean, the bursts of
the other containers hid the difference: 0.08 W with an error of 0.55. A
second run repeats the measurement with the median already chosen.

## Result

The processor uses about 0.3 W more with the output awake, and the reader and
PipeWire 0.2 % of a CPU each. Both runs have ten seconds in each state.
Median of each state, median difference of the pairs and its 95 % interval:

- First run, 30 pairs. Package: 4.42 W awake and 4.14 stopped, 0.23 W more
  (0.11 to 0.26), in 27 pairs. Cores: 0.16 W more (0.10 to 0.19), in 27.
- Second run, 16 pairs. Package: 4.33 W awake and 4.06 stopped, 0.30 W more
  (0.22 to 0.35), in 13 pairs. Cores: 0.19 W more (0.14 to 0.23), in 16.
- CPU of the reader: 0.25 and 0.20 %. CPU of PipeWire: 0.20 % in both. With
  the output stopped both use none.

Data of both runs.

## Limits

The sink has no sound card. A codec that stays awake adds its own
consumption, which has to be measured on the battery of a laptop.
