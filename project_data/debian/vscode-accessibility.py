#!/usr/bin/env python3
"""Turns on screen reader support in VS Code and its open builds, and restores it on removal.

Usage: vscode-accessibility.py enable|restore [--home DIR]

`enable` touches only the editors already used in this account. For each one it sets
`force-renderer-accessibility` in `argv.json` and `editor.accessibilitySupport` in the user
`settings.json`. It saves each file as it was under `~/.config/blindtext/vscode-before/`, once,
at the same path relative to the home folder.
`restore` puts those copies back, or removes files that did not exist before. If a file changed
since then, it only takes back its own key, so later changes of the user stay. It goes by the
saved copies, so an editor that was removed meanwhile gets its files back too.
"""

import argparse
import json
import os
import re
import shutil
import stat
import sys
import tempfile
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

# Editor command, argv.json folder and settings folder, relative to the home folder.
EDITORS = (
    ("code", ".vscode", ".config/Code/User"),
    ("code-oss", ".vscode-oss", ".config/Code - OSS/User"),
    ("codium", ".vscode-oss", ".config/VSCodium/User"),
)
find_command = shutil.which
ARGV_KEY = "force-renderer-accessibility"
SETTINGS_KEY = "editor.accessibilitySupport"
ABSENT = ".absent"
# Where a file that existed was, because a link may lead to another one later.
TARGET = ".target"
MOVED = "lleva ahora a otro archivo y no lo toqué"
# A string, a comment or any other single character of JSONC.
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|//[^\n]*|/\*.*?\*/|.', re.DOTALL)


# Blanks comments and trailing commas without moving anything, so JSONC reads as JSON.
def plain_json(text: str) -> str:
    result, comma = list(text), None
    for match in TOKEN.finditer(text):
        token = match[0]
        if token.startswith(("//", "/*")):
            result[match.start() : match.end()] = re.sub(r"[^\n]", " ", token)
        elif token == ",":  # noqa: S105 # a piece of the text, not a secret
            comma = match.start()
        elif not token.isspace():
            if token in "}]" and comma is not None:  # noqa: S105 # a piece of the text, not a secret
                result[comma] = " "
            comma = None
    return "".join(result)


# Reads a JSONC object; an empty file is an empty object.
def read_object(text: str) -> dict[Any, Any]:
    current = json.loads(plain_json(text) if text.strip() else "{}")
    if not isinstance(current, dict):
        raise ValueError("not an object")  # noqa: TRY004 # who calls it expects this one
    return current


# Finds where a top-level key starts and where its value starts and ends.
def find_property(plain: str, key: str) -> tuple[Any, Any, Any]:
    depth = 0
    for match in TOKEN.finditer(plain):
        token = match[0]
        if token in "{[":  # noqa: S105 # a piece of the text, not a secret
            depth += 1
        elif token in "}]":  # noqa: S105 # a piece of the text, not a secret
            depth -= 1
        elif depth == 1 and token == json.dumps(key):
            colon = re.compile(r"\s*:\s*").match(plain, match.end())
            if colon:
                end = json.JSONDecoder().raw_decode(plain, colon.end())[1]
                return match.start(), colon.end(), end
    raise ValueError("key not found")


# Checks that an edit changed one key and nothing else.
def checked(text: str, expected: dict[Any, Any]) -> str:
    if read_object(text) != expected:
        raise ValueError("unexpected result")
    return text


# Sets one top-level key in a JSONC object, keeping comments and the rest of the text.
def set_key(text: str, key: str, value: bool | str) -> str:
    text = text if text.strip() else "{\n}\n"
    current, plain, encoded = read_object(text), plain_json(text), json.dumps(value)
    if key in current:
        if current[key] == value:
            return text
        _, start, end = find_property(plain, key)
        changed = text[:start] + encoded + text[end:]
    else:
        start = plain.index("{") + 1
        separator = "," if current else ""
        changed = f'{text[:start]}\n\t"{key}": {encoded}{separator}{text[start:]}'
    return checked(changed, {**current, key: value})


# Removes one top-level key with its comma, keeping comments and the rest of the text.
def remove_key(text: str, key: str) -> str:
    current, plain = read_object(text), plain_json(text)
    start, _, end = find_property(plain, key)
    following = re.compile(r"\s*,").match(plain, end)
    before = text[:start].rstrip()
    if following:
        # a comment of the user may be between the value and its comma
        text = text[: following.end() - 1] + text[following.end() :]
    else:
        comma = len(plain[:start].rstrip()) - 1
        before = before[:comma] + before[comma + 1 :] if plain[comma] == "," else before
    del current[key]
    return checked(before + text[end:], current)


# Reads a file with its own line endings. A pipe or a device would wait for ever.
def read(path: Path) -> str:
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NONBLOCK), "rb") as source:
        if not stat.S_ISREG(os.fstat(source.fileno()).st_mode):
            raise OSError(f"{path} is not a file")
        return source.read().decode("utf-8")


# Gives the permissions of a file, or those of a new one.
def permissions(path: Path) -> int:
    if path.exists():
        return path.stat().st_mode & 0o7777
    mask = os.umask(0)
    os.umask(mask)
    return 0o666 & ~mask


# Replaces a file at once, keeping its permissions and a link that leads to it.
def write(path: Path, text: str, mode: int | None = None) -> None:
    target = path.resolve()
    target.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix=target.name + ".", dir=target.parent)
    try:
        with os.fdopen(descriptor, "wb") as output:
            os.fchmod(output.fileno(), permissions(target) if mode is None else mode)
            output.write(text.encode("utf-8"))
        Path(temporary).replace(target)
    except OSError:
        Path(temporary).unlink()
        raise


# Tells whether the file was already changed, and how it was is kept.
def has_copy(backup: Path) -> bool:
    return backup.exists() or Path(str(backup) + ABSENT).exists()


# Saves the file as it was, once, so restore can put it back.
def back_up(path: Path, backup: Path, text: str) -> None:
    if has_copy(backup):
        return
    backup.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        write(backup, text, permissions(path))
        Path(str(backup) + TARGET).write_text(str(path.resolve()), encoding="utf-8")
    else:
        # where a link of the user leads now, because it may lead to another file later
        Path(str(backup) + ABSENT).write_text(str(path.resolve()), encoding="utf-8")


# Writes the key in one editor file, after saving how it was.
def enable_file(path: Path, backup: Path, key: str, value: bool | str) -> bool:
    text = read(path) if path.exists() else ""
    changed = set_key(text, key, value)
    if changed == text:
        return False
    back_up(path, backup, text)
    write(path, changed)
    return True


# Tells whether a link leads now to another file, which is not the one that was changed. The older
# notes do not say where it was, or do not exist: then any link may have changed.
def leads_elsewhere(path: Path, backup: Path, home: Path) -> bool:
    absent, target = Path(str(backup) + ABSENT), Path(str(backup) + TARGET)
    note = absent if absent.exists() else target
    changed = read(note) if note.exists() else ""
    return path.resolve() != Path(changed or home.resolve() / path.relative_to(home))


# Takes back what `enable` did in one file and tells what happened, or nothing to tell.
def restore_file(path: Path, backup: Path, home: Path, key: str, value: bool | str) -> str | None:
    absent = Path(str(backup) + ABSENT)
    if not path.exists() or not has_copy(backup):
        return None
    if leads_elsewhere(path, backup, home):
        return MOVED
    original = "" if absent.exists() else read(backup)
    text = read(path)
    if text == set_key(original, key, value):
        # a link of the user stays, and what it leads to is missing again
        path.resolve().unlink() if absent.exists() else write(path, original)
        return "quedó como antes de instalar"
    if read_object(text).get(key) != value:
        return "tiene tu propio ajuste y no lo toqué"
    before = read_object(original)
    write(path, set_key(text, key, before[key]) if key in before else remove_key(text, key))
    return "ya no tiene mi ajuste, y tus otros cambios siguen"


# Tells whether an editor is installed, or was used in this account. One that nobody has opened yet
# has no folders, and its first window would say nothing.
def is_used(home: Path, name: str, settings: str) -> bool:
    return (home / settings).is_dir() or find_command(name) is not None


# Lists the files of the editors that are accepted; the saved copies have the same paths.
def targets(accepts: Callable[..., Any]) -> Iterator[Any]:
    seen = set()
    for name, data, settings in EDITORS:
        for relative, key, value in (
            (Path(data) / "argv.json", ARGV_KEY, True),
            (Path(settings) / "settings.json", SETTINGS_KEY, "on"),
        ):
            if relative not in seen and accepts(name, data, settings):
                seen.add(relative)
                yield name, relative, key, value


def enable(home: Path, state: Path) -> int:
    failed = 0
    for name, relative, key, value in targets(
        lambda name, _, settings: is_used(home, name, settings)
    ):
        path = home / relative
        try:
            if has_copy(state / relative) and leads_elsewhere(path, state / relative, home):
                print(f"En {name}, {path.name} {MOVED}. Activá ahí la accesibilidad si la querés.")
            elif enable_file(path, state / relative, key, value):
                print(f"Activé la accesibilidad en {name}: {path.name}.")
        except (OSError, ValueError):
            print(f"No pude cambiar {path}; lo dejo como estaba.")
            failed = 1
    return failed


# Deletes a saved copy that is no longer needed, and the folders that it leaves empty.
def forget(backup: Path, state: Path) -> None:
    for saved in (backup, Path(str(backup) + ABSENT), Path(str(backup) + TARGET)):
        saved.unlink(missing_ok=True)
    for folder in backup.parents:
        if not folder.is_dir() or any(folder.iterdir()):
            return
        folder.rmdir()
        if folder == state:
            return


def restore(home: Path, state: Path) -> int:
    failed = 0
    for name, relative, key, value in targets(lambda *editor: True):
        path, backup = home / relative, state / relative
        if backup.exists() and not path.exists():
            print(f"{path} no está. Si vuelve, la copia de antes está en {backup}.")
            continue
        try:
            outcome = restore_file(path, backup, home, key, value)
            if outcome:
                print(f"En {name}, {path.name} {outcome}.")
            if outcome == MOVED and backup.exists():
                print(f"La copia de antes está en {backup}.")
            else:
                forget(backup, state)
        except (OSError, ValueError):
            print(f"No pude devolver {path}. La copia de antes está en {backup}.")
            failed = 1
    return failed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    parser.add_argument("action", choices=("enable", "restore"))
    parser.add_argument("--home", type=Path, default=Path.home())
    arguments = parser.parse_args()
    state = arguments.home / ".config" / "blindtext" / "vscode-before"
    action = enable if arguments.action == "enable" else restore
    return action(arguments.home, state)


if __name__ == "__main__":
    sys.exit(main())
