# 0141. There is no frozen debt, and the probes share their pieces

Date: 2026-12-31. It ends what [0029](0029-estandar-global.md) began.

## Decision

- `docs/estandar/congelado.json` and `docs/estandar/frozen-scripts.txt` are empty. A new function over the limits, or a new
  notice of `ruff` or `shellcheck`, fails at once: there is no list where it could wait.
- An exception still needs its reason and a decision, as before.
- The list no longer knows the Spanish names of before the translation, because no entry has them. The tools of that
  migration, in `scripts/ingles`, are gone.

## The probes with real programs

The examples of `end_to_end_tests` had the longest functions. Each one is now a list of stages with a name, and what they
repeated is in one place:

- `keyboard_common`: opening a monitor, reading a pair of events, waiting for the script and closing.
- `support/native_output.rs`: the private session of audio, the life of a callback, its trace and the closing.
- `support/mix_probe.rs`: a mixer whose channels change while it plays.
- `support/virtual_keyboards.rs`: a keyboard of `uinput` that only the probe uses.

The probes of the output have tests of their own, which now run with the rest.

## What to know

- Python 3.13 evaluates the annotations of a function when it loads it, and 3.14 does not. A script that uses `gi` needs
  `from __future__ import annotations`, and the scripts are tried in Debian.
- `monitor_repetition` without the repeater of the reader fails in GNOME 48 and KWin 6.3, which do not repeat a captured
  key. The reader repeats it by itself.
