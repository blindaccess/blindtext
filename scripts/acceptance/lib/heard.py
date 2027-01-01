"""Read what the reader said in a check, with the time of each phrase and of each step."""

from __future__ import annotations

import re
import sys
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path

SECOND = 1_000_000_000
CLOSED = "Lector cerrado."


class Wrong(Exception):
    """The reader did not do what the check asks."""


def require(condition: object, message: str) -> None:
    if not condition:
        raise Wrong(message)


@dataclass(frozen=True)
class Phrase:
    at: int
    text: str


# Read lines that begin with a time in nanoseconds.
def read_times(path: Path, separator: str) -> list[Phrase]:
    phrases = []
    for line in path.read_text(encoding="utf-8").splitlines():
        at, _, text = line.partition(separator)
        phrases.append(Phrase(int(at), text))
    return phrases


@dataclass(frozen=True)
class Session:
    """The phrases, the steps of the check and the stretches with sound."""

    phrases: list[Phrase]
    steps: list[Phrase]
    sounds: list[tuple[int, int]]

    # The reader leaves the times beside the phrases, and the recorder leaves the stretches.
    @classmethod
    def load(cls, speech: Path, base: Path | None) -> Session:
        phrases = read_times(Path(f"{speech}.times"), "\t")
        if base is None:
            return cls(phrases, [], [])
        sounds = []
        for line in Path(f"{base}.tramos").read_text(encoding="utf-8").splitlines():
            first, last = re.findall(r"ns_\w+=(\d+)", line)[:2]
            sounds.append((int(first), int(last)))
        return cls(phrases, read_times(Path(f"{base}.pasos"), " "), sounds)

    def texts(self) -> list[str]:
        return [phrase.text for phrase in self.phrases]

    # The time of a step and of the one that follows it.
    def span(self, name: str) -> tuple[int, int]:
        for index, step in enumerate(self.steps):
            if step.text == name:
                following = self.steps[index + 1 : index + 2]
                return step.at, following[0].at if following else sys.maxsize
        message = f"the step {name} never came"
        raise Wrong(message)

    # What was said after a step and before the next one.
    def during(self, name: str) -> list[str]:
        start, end = self.span(name)
        return [phrase.text for phrase in self.phrases if start <= phrase.at < end]

    # The same without the farewell, which has no step of its own.
    def answers(self, name: str) -> list[str]:
        return [text for text in self.during(name) if text != CLOSED]

    # How long something sounded between two times, without the silence in between.
    def heard(self, start: int, end: int) -> int:
        return sum(max(0, min(last, end) - max(first, start)) for first, last in self.sounds)


# Ask for some words in the only answers of a step.
def expect(session: Session, step: str, *words: str) -> None:
    said = session.answers(step)
    require(len(said) == len(words), f"{step}: {len(words)} phrases were expected and not {said}")
    for word, text in zip(words, said, strict=True):
        require(word in text, f"{step}: {word!r} is not in {text!r}")


# Each answer has to come in its own step, and a step without one has none. Only the phrases that
# could be an answer count.
def expect_each(
    session: Session, answers: Mapping[str, str | None], is_answer: Callable[[str], object]
) -> None:
    for step, expected in answers.items():
        said = [text for text in session.during(step) if is_answer(text)]
        wanted = [] if expected is None else [expected]
        require(said == wanted, f"{step}: {wanted} was expected and not {said}")
