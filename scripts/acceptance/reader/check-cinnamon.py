"""Try the reader in a real Cinnamon session on X11, with a keyboard of `uinput`.

Usage, as root in the VM with the kernel 6.12: check-cinnamon.py READER_BINARY NEW_OUTPUT_FOLDER

The VM has no graphics card, so Xorg uses the driver of the package xserver-xorg-video-dummy.

It opens the session on the terminal 2, types in a window, asks for its title, opens the menu of
Cinnamon and searches in it, changes the window and opens the desktop. It prints the keys that
reached
the window and what the reader said at each step.
"""

import importlib.util
import os
import pwd
import shutil
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("two_keyboards", HERE / "check-two-keyboards.py")
base = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = base
spec.loader.exec_module(base)
# The installer gives Cinnamon this extension, without which its menu says nothing.
EXTENSION = HERE.parents[2] / "project_data/cinnamon/blindtext-menu@blindtext"
SUPER, ALT, TAB, ESCAPE, DOWN, UP, ENTER, D = 125, 56, 15, 1, 108, 103, 28, 32

# Xorg only takes a file of this folder, so its name is a new one each time.
SCREEN = Path(f"/etc/X11/blindtext-dummy-{os.getpid()}.conf")
SCREEN_TEXT = """Section "Device"
  Identifier "card"
  Driver "dummy"
  VideoRam 32768
EndSection
Section "Screen"
  Identifier "screen"
  Device "card"
  DefaultDepth 24
EndSection
"""
SESSION = """#!/bin/sh
export XDG_CURRENT_DESKTOP=X-Cinnamon XDG_SESSION_DESKTOP=cinnamon
export DESKTOP_SESSION=cinnamon LIBGL_ALWAYS_SOFTWARE=1
export XDG_CONFIG_HOME={output}/config XDG_CACHE_HOME={output}/cache XDG_DATA_HOME={output}/data
export GSETTINGS_BACKEND=keyfile
gsettings set org.cinnamon.desktop.interface toolkit-accessibility true
gsettings set org.gnome.desktop.interface toolkit-accessibility true
gsettings set org.cinnamon enabled-extensions "['{extension}']"
sh -c 'BLINDTEXT_REGISTRAR_DICHOS={output}/reader.speech {reader} 2>{output}/reader.log' &
sh -c 'sleep 14; exec python3 {output}/key-window.py {output}/keys.log 2>{output}/window.log' &
exec cinnamon-session --session cinnamon >{output}/cinnamon.log 2>&1
"""


def open_session(reader: Path, output: Path) -> None:
    with SCREEN.open("x", encoding="utf-8") as screen:
        base.OPENED.append(SCREEN)
        screen.write(SCREEN_TEXT)
    session = output / "session.sh"
    session.write_text(SESSION.format(output=output, reader=reader, extension=EXTENSION.name))
    shutil.copytree(EXTENSION, output / "data/cinnamon/extensions" / EXTENSION.name)
    start = output / "start.sh"
    start.write_text(
        f"#!/bin/sh\nexec dbus-run-session -- xinit {session} -- :7 vt{base.HOME_TERMINAL} "
        f"-keeptty -nolisten tcp -config {SCREEN.name} >{output}/xorg.log 2>&1\n"
    )
    shutil.copy(base.WINDOW, output / "key-window.py")
    owner = pwd.getpwnam(base.USER)
    for path in (output, *output.rglob("*")):
        os.chown(path, owner.pw_uid, owner.pw_gid)
        path.chmod(0o755)
    base.mask_prompts()
    subprocess.run(
        [
            "systemd-run",
            "--quiet",
            f"--unit={base.UNIT}",
            f"--uid={base.USER}",
            "-p",
            "PAMName=login",
            "-p",
            f"TTYPath=/dev/tty{base.HOME_TERMINAL}",
            "-p",
            "StandardInput=tty",
            "-p",
            "TTYReset=yes",
            "-E",
            "XDG_SEAT=seat0",
            "-E",
            f"XDG_VTNR={base.HOME_TERMINAL}",
            "-E",
            "XDG_SESSION_TYPE=x11",
            "-E",
            "XDG_SESSION_CLASS=user",
            str(start),
        ],
        check=True,
    )
    base.CREATED.append(base.UNIT)
    base.remember_session()
    base.show_terminal(base.HOME_TERMINAL)


# The steps that need an answer. The escape and the desktop may have nothing to say.
ANSWERED = {"letter a", "title", "where am I", "menu", "search t", "down", "change window"}


# Tell the steps after which nothing was said until the next one.
def silent_steps(times: Path, marks: list[tuple[str, int]]) -> list[str]:
    if not times.exists():
        return [name for name, _ in marks] or ["the whole session"]
    said = [int(line.partition("\t")[0]) for line in times.read_text(encoding="utf-8").splitlines()]
    ends = [at for _, at in marks[1:]] + [float("inf")]
    missing = ANSWERED - {name for name, _ in marks}
    silent = [
        name
        for (name, start), end in zip(marks, ends)
        if name in ANSWERED and not any(start <= at < end for at in said)
    ]
    return silent + sorted(missing)


# What the first steps have to say, which no other notice says: the letter and the title of the
# window.
SAID = {"letter a": "a", "title": "Key window"}


# Tell what is wrong in the steps whose answer is known: the key has to reach the window whole, and
# both the letter and the title have to be said.
def wrong_answers(times: Path, marks: list[tuple[str, int]], typed: str) -> list[str]:
    wrong = [] if typed == "press a release a" else [f"the window received {typed!r}"]
    lines = times.read_text(encoding="utf-8").splitlines() if times.exists() else []
    said = base.said_by_step(lines, marks)
    if SAID["letter a"] not in said.get("letter a", []):
        wrong.append("the letter was not said")
    if not any(SAID["title"] in text for text in said.get("title", [])):
        wrong.append("the title was not said")
    return wrong


def main() -> int:
    reader, output = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    base.refuse_busy_terminal()
    output.mkdir(mode=0o755)
    reader = base.own_copy(reader, output)
    subprocess.run(["modprobe", "uinput"], check=True)
    keyboard = base.Keyboard("First keyboard")
    base.wait_for(keyboard.path, 5, "the keyboard")
    time.sleep(0.5)
    log, marks, typed = output / "keys.log", [], ""

    def step(name: str, action: Callable[..., Any], pause: float = 2.0) -> None:
        marks.append((name, time.monotonic_ns()))
        action()
        time.sleep(pause)

    try:
        base.allow(*map(str, Path("/dev/input").glob("event*")))
        open_session(reader, output)
        base.wait_for(log.exists, 60, "the window")
        base.wait_for(keyboard.is_captured, 15, "the capture")
        time.sleep(4)
        before = log.stat().st_size
        step("letter a", lambda: keyboard.tap(base.LETTERS["a"]))
        typed = " ".join(log.read_text()[before:].split())
        step("title", lambda: keyboard.tap(base.INSERT, base.LETTERS["t"]))
        step("where am I", lambda: keyboard.tap(base.INSERT, TAB))
        step("menu", lambda: keyboard.tap(SUPER), 3)
        step("search t", lambda: keyboard.tap(base.LETTERS["t"]), 3)
        step("down", lambda: keyboard.tap(DOWN))
        step("down", lambda: keyboard.tap(DOWN))
        step("escape", lambda: (keyboard.tap(ESCAPE), keyboard.tap(ESCAPE)))
        step("change window", lambda: keyboard.tap(ALT, TAB))
        step("show desktop", lambda: keyboard.tap(SUPER, D))
        subprocess.run(["pkill", "-TERM", "-u", base.USER, "-f", f"^{reader}$"], check=False)
        base.wait_for((output / "reader.speech").exists, 10, "what the reader said")
        time.sleep(0.5)
    finally:
        owned = [lambda: SCREEN.unlink(missing_ok=True)] if SCREEN in base.OPENED else []
        base.do_all([base.close_session, *owned])
        print("keys:", " ".join(log.read_text().split()) if log.exists() else "none")
        print("steps:", [name for name, _ in marks])
        speech = output / "reader.speech"
        said = speech.read_text().splitlines() if speech.exists() else []
        print("\n".join(said) or "no speech")
    silent = silent_steps(Path(f"{speech}.times"), marks)
    wrong = wrong_answers(Path(f"{speech}.times"), marks, typed)
    print("silent steps:", silent or "none")
    print("wrong:", "; ".join(wrong) or "nothing")
    return 1 if silent or wrong else 0


if __name__ == "__main__":
    sys.exit(main())
