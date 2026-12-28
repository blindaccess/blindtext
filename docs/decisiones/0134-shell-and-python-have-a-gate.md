# 0134. Shell and Python have a gate too

Date: 2026-12-27.

## Decision

- `scripts/check-scripts.py` runs `shellcheck` and `ruff` on every script outside `docs/mediciones`, which is
  evidence and stays as it was measured. `ruff.toml` has the rules.
- What the old scripts do not meet is in [frozen-scripts.txt](../estandar/frozen-scripts.txt): the rule, the file,
  how many times and why. Something new fails, and something that got better has to leave the list with
  `--achicar`. Nothing enters it by itself.
- `scripts/verify_project.sh` runs it on the Mac, before an integration. It reads the same files with the same
  result on any system, so the Linux machine does not need the tools. Its own tests run on both.

## The old scripts keep their format

Several checks with real programs cut other scripts by their exact text: `drive-text.py`, for example. A formatter
would break them, and only a run in Linux would tell. So `ruff format` goes one file at a time:

- Look for who reads the file as text: `git grep -n NAME.py -- scripts`.
- Format it in its own commit, run the checks that use it and shorten the list.

## Consequences

- A new script needs types, no findings and the format of `ruff`.
- A new version of the tools can have more rules. Its findings are corrected, or added to the list by hand with a
  reason, in a commit of its own.
