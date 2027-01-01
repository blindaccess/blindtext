# 0138. The gate compares the speed, the loop has its own error, and the closing guides are gone

Date: 2026-12-29. It goes on from [0137](0137-where-each-part-of-the-reader-goes.md).

## Speed

- The gate already had a synthetic run against a fixed line. It does not tell that a version is a little slower than the
  one before, and the line gets old.
- `scripts/compare-with-previous.py` moves the focus with the previous reader and with this one, in turns, and compares
  the medians and the 95th percentiles of the reader's own work and of the first sound. `verify_project.sh` runs it in
  the step `latencia`.
- The previous reader comes in `BLINDTEXT_PREVIOUS_READER`. `scripts/vm/gate.sh` takes the package of the version that
  the tree still has, and no other.
  Without it the step is skipped, and a skipped step gives no evidence.
- The first one is [1.08.21 against 1.08.22](../mediciones/2026-12-29-against-the-previous-version/README.md).
- A loss is repeated once with other seeds. The limits are above the noise between two rounds of one reader.

## Errors

- The loop ends with `LoopError`, which says which part does not work any more. The ports have their own: `VoiceBroken`,
  `SpeechRefusal`, `QueryRefusal`, `KeyboardUnreachable`, `KeyboardUnavailable` and `SessionRefused`. Each variant is
  something different that the caller can do.
- Only the program, in `startup_layer`, joins them in a `Box<dyn Error>`, because it only prints the cause and ends.

## Closing guides

- The rule `guia_cierre` asked for a comment at the end of each long block. The comments by section took its place, and
  the check already left it out. The rule, its code and its 54 entries of the frozen list are gone.
