"""Judge what the reader said in a check with real programs.

Usage: judge.py CHECK SPEECH [BASE]
SPEECH is the capture of the reader, with its times beside it. BASE is the output of
measure-text.sh, whose steps and sounds are read too.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import judge_desktop
import judge_reading
import judge_steps
from heard import Session, Wrong, require

CHECKS = {**judge_desktop.CHECKS, **judge_reading.CHECKS, **judge_steps.CHECKS}


# A reader that fails while it closes has said the same.
def require_clean_end(state: Path) -> None:
    code = state.read_text(encoding="utf-8").strip()
    require(code == "0", f"the reader ended with {code or 'nothing'}")


def main() -> int:
    name, speech, *base = sys.argv[1:]
    try:
        if base:
            require_clean_end(Path(f"{base[0]}.estado"))
        session = Session.load(Path(speech), Path(base[0]) if base else None)
        CHECKS[name](session)
    except (Wrong, OSError) as error:
        print(f"{name}: {error}", file=sys.stderr)
        return 1
    print(f"{name}: what was said is right")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
