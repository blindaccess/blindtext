#!/usr/bin/env python3
"""Check the shell and Python scripts: check-scripts.py [--achicar | --congelar].

What the old scripts do not meet is in docs/estandar/frozen-scripts.txt, which only gets shorter.
Exit codes: 0 all met, 1 something new or something to take out of the list, 2 a tool is missing.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from collections import Counter
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

FROZEN = Path("docs/estandar/frozen-scripts.txt")
# What was measured is kept as it was.
EVIDENCE = ":(exclude)docs/mediciones"
OLD = "from before this check"
HEADER = """# What the old scripts do not meet: rule | file | count | reason. It only gets shorter:
# python3 -B scripts/check-scripts.py --achicar
"""

Key = tuple[str, str]


class ToolError(Exception):
    """A tool that did not give a report that can be read."""


@dataclass(frozen=True)
class Finding:
    """One thing that a tool says about a line."""

    rule: str
    path: str
    line: int
    message: str


@dataclass(frozen=True)
class Entry:
    """How many times an old script does not meet a rule, and why that is left."""

    count: int
    reason: str


# The names of the list start at the top of the tree.
def go_to_root() -> None:
    command = ["git", "rev-parse", "--show-toplevel"]
    top = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    os.chdir(top.removesuffix("\n"))


# The scripts of the tree, also the ones that are not added yet.
def list_files(pattern: str) -> list[str]:
    command = [
        "git",
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        pattern,
        EVIDENCE,
    ]
    names = subprocess.run(command, check=True, capture_output=True, text=True).stdout.split("\0")
    return sorted({name for name in names if name and Path(name).is_file()})


# These tools give 1 when they find something. Any other end, also by a signal, is a failure.
def read_report(command: list[str]) -> list[dict]:
    result = subprocess.run(command, check=False, capture_output=True, text=True)
    try:
        report = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ToolError(f"{command[0]} gave no report: {result.stderr.strip()}") from error
    if result.returncode not in (0, 1):
        raise ToolError(f"{command[0]} ended with {result.returncode}: {result.stderr.strip()}")
    if not isinstance(report, list):
        raise ToolError(f"{command[0]} gave no list of findings")
    return report


# A script can also have another extension, or none: its first line says what it is.
def list_scripts(pattern: str, is_kind: Callable[[Path], bool]) -> list[str]:
    known = {".sh", ".py"}
    bare = [
        name for name in list_files("*") if Path(name).suffix not in known and is_kind(Path(name))
    ]
    return sorted({*list_files(pattern), *bare})


# The names in the first line, where the interpreter can come after `env` and its options.
def interpreters(path: Path) -> set[bytes]:
    with path.open("rb") as file:
        first = file.readline(80)
    if not first.startswith(b"#!"):
        return set()
    return {word.rsplit(b"/", 1)[-1] for word in first[2:].split()}


def is_shell(path: Path) -> bool:
    return not interpreters(path).isdisjoint({b"sh", b"bash"})


def is_python(path: Path) -> bool:
    return any(re.fullmatch(rb"python[0-9.]*", name) for name in interpreters(path))


def check_shell(files: list[str]) -> list[Finding]:
    options = ["--external-sources", "--source-path=SCRIPTDIR", "--format=json"]
    report = read_report(["shellcheck", *options, "--", *files])
    return [
        Finding(f"SC{item['code']}", item["file"], item["line"], item["message"]) for item in report
    ]


# A file that ruff cannot read has no rule. Its format is one finding, whatever its size.
def check_python(files: list[str]) -> list[Finding]:
    root = Path.cwd().resolve()
    options = ["--no-cache", "--output-format=json"]
    lint = read_report(["ruff", "check", *options, "--", *files])
    style = read_report(["ruff", "format", "--check", *options, "--", *files])
    findings = [
        Finding(
            item["code"] or "syntax",
            Path(item["filename"]).resolve().relative_to(root).as_posix(),
            item["location"]["row"],
            item["message"],
        )
        for item in lint
    ]
    unformatted = {Path(item["filename"]).resolve().relative_to(root).as_posix() for item in style}
    return findings + [
        Finding("format", path, 1, "needs ruff format") for path in sorted(unformatted)
    ]


def read_frozen(path: Path) -> dict[Key, Entry]:
    entries: dict[Key, Entry] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        rule, name, count, reason = line.split(" | ", 3)
        entries[rule, name] = Entry(int(count), reason)
    return entries


def write_frozen(path: Path, entries: dict[Key, Entry]) -> None:
    lines = [
        f"{rule} | {name} | {item.count} | {item.reason}\n"
        for (rule, name), item in sorted(entries.items())
    ]
    path.write_text(HEADER + "".join(lines), encoding="utf-8")


# Never goes up and never adds: only what is already better.
def shrink(frozen: dict[Key, Entry], counts: Counter[Key]) -> dict[Key, Entry]:
    return {
        key: Entry(min(entry.count, counts[key]), entry.reason)
        for key, entry in frozen.items()
        if counts[key]
    }


# Say every line of a rule that a file meets less than before.
def report_new(findings: list[Finding], counts: Counter[Key], frozen: dict[Key, Entry]) -> bool:
    worse = {key for key, count in counts.items() if key not in frozen or count > frozen[key].count}
    for item in findings:
        if (item.rule, item.path) in worse:
            print(f"{item.path}:{item.line}: {item.rule} {item.message}")
    for key in sorted(worse & frozen.keys()):
        print(f"{key[1]}: {key[0]} had {frozen[key].count} and now has {counts[key]}")
    return bool(worse)


def report_better(counts: Counter[Key], frozen: dict[Key, Entry]) -> bool:
    better = [key for key, entry in frozen.items() if counts[key] < entry.count]
    for rule, name in sorted(better):
        print(f"{name}: {rule} went down from {frozen[rule, name].count} to {counts[rule, name]}")
    if better:
        print("shorten the list with: python3 -B scripts/check-scripts.py --achicar")
    return bool(better)


def parse_options() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Check the shell and Python scripts.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--achicar", action="store_true", help="take out of the list what is already corrected"
    )
    mode.add_argument("--congelar", action="store_true", help="write the list for the first time")
    return parser.parse_args()


def main() -> int:
    options = parse_options()
    missing = [tool for tool in ("shellcheck", "ruff") if shutil.which(tool) is None]
    if missing:
        print(f"missing: {' and '.join(missing)}. On the Mac: brew install {' '.join(missing)}")
        return 2
    go_to_root()
    if options.congelar and FROZEN.exists():
        print(f"error: {FROZEN} is already there, and it only gets shorter")
        return 1
    shell, python = list_scripts("*.sh", is_shell), list_scripts("*.py", is_python)
    findings = (check_shell(shell) if shell else []) + (check_python(python) if python else [])
    counts = Counter((item.rule, item.path) for item in findings)
    if options.congelar:
        write_frozen(FROZEN, {key: Entry(count, OLD) for key, count in counts.items()})
    frozen = read_frozen(FROZEN) if FROZEN.exists() else {}
    if options.achicar:
        frozen = shrink(frozen, counts)
        write_frozen(FROZEN, frozen)
    worse = report_new(findings, counts, frozen)
    better = report_better(counts, frozen)
    total = sum(entry.count for entry in frozen.values())
    print(f"scripts: {len(shell)} of shell and {len(python)} of Python; {total} frozen findings")
    return 1 if worse or better else 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except ToolError as failure:
        print(f"error: {failure}", file=sys.stderr)
        raise SystemExit(1) from None
