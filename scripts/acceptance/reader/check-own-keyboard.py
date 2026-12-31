"""Try in a real Sway session what the audit changed in the reader's own keyboard.

Usage: check-own-keyboard.py LIVE_IMAGE PACKAGES READER_BINARY NEW_OUTPUT_FOLDER
"""

import re
import runpy
import subprocess
import sys
from pathlib import Path
from typing import Any, Protocol


class LiveSeat(Protocol):
    """What the scenes use of the virtual machine."""

    # Run one guest command and give what it wrote.
    def command(self, command: str) -> str: ...


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
COMPOSITOR = ROOT / "scripts/acceptance/compositors/check-compositor.py"
check = runpy.run_path(str(COMPOSITOR))
step, start, install = check["step"], check["start"], check["install"]
SWAY = "swaymsg -s $(ls $XDG_RUNTIME_DIR/sway-ipc.*)"
READER = check["READER"]


# Start the reader again and keep what it says in a file.
def launch(seat: LiveSeat, name: str, before: str = "") -> None:
    seat.command(
        f"pkill -TERM -x -f blindtext; sleep 2; {before} "
        f"{SWAY} exec 'env BLINDTEXT_REGISTRAR_DICHOS=/tmp/{name}.speech blindtext' >/dev/null; "
        f"until_check {READER} >/dev/null 2>&1; sleep 2"
    )


# End the reader and give what it said.
def said(seat: LiveSeat, name: str) -> list[Any]:
    text = seat.command(
        f"pkill -TERM -x -f blindtext; until_check test -s /tmp/{name}.speech; "
        f"cut -f2 /tmp/{name}.speech"
    )
    return [line for line in text.splitlines() if not line.startswith("user@")]


# The locks are said as the applications see them, although the lights do not follow.
def locks(seat: LiveSeat) -> list[Any]:
    launch(seat, "locks")
    for key in (
        "insert-f8",
        "caps_lock",
        "insert-f8",
        "caps_lock",
        "num_lock",
        "insert-f8",
        "num_lock",
    ):
        step(seat, key, key)
    return said(seat, "locks")


# A stop from the terminal does not stop the reader, which would keep the keyboard.
def terminal_stop(seat: LiveSeat) -> tuple[Any, Any]:
    launch(seat, "stop")
    state = seat.command(
        "pkill -TSTP -x -f blindtext; sleep 1; ps -o stat= -p $(pgrep -x -f blindtext)"
    ).splitlines()[-1]
    typed = step(seat, "typed", "a")
    said(seat, "stop")
    return state, typed


# A display server of root owns the terminal, and logind still knows whose session it is.
def terminal_of_root(seat: LiveSeat) -> tuple[Any, Any]:
    launch(seat, "root", "tty=/dev/$(cat /sys/class/tty/tty0/active); sudo -n chown root $tty; ")
    typed = step(seat, "typed", "a")
    phrases = said(seat, "root")
    seat.command("sudo -n chown user /dev/$(cat /sys/class/tty/tty0/active)")
    return typed, phrases


# A keyboard with wheels and a volume axis gives its keys to the reader and its turns to the
# desktop.
def wheels(seat: LiveSeat) -> tuple[list[Any], Any]:
    launch(seat, "wheels")
    text = seat.command("sudo -n python3 /mnt/new/fake-keyboard.py wheels")
    return [line for line in text.splitlines() if line.startswith("got ")], said(seat, "wheels")


# No desktop listens to the volume axis, so the reader does not copy it.
def volume_axis(seat: LiveSeat) -> list[Any]:
    text = seat.command("sudo -n python3 /mnt/new/fake-keyboard.py libinput")
    return [line for line in text.splitlines() if line.startswith("libinput after")]


# Another program has every keyboard, so the reader tells that it has no keys, once.
def nothing_captured(seat: LiveSeat) -> tuple[Any, Any]:
    seat.command(
        "sudo -n sh -c 'python3 /mnt/new/fake-keyboard.py hold 14 >/tmp/hold.log 2>&1 &'; sleep 1"
    )
    launch(seat, "held")
    seat.command("sleep 12; cat /tmp/hold.log")
    typed = step(seat, "typed", "a")
    return typed, said(seat, "held")


# The key and the turns of both wheels come out once and in order, and the volume axis does not. The
# wheels also tell each turn in smaller parts, with other codes.
def turns_kept(got: list[str]) -> bool:
    sent = ((1, 37, 1), (1, 37, 0), (2, 8, 1), (2, 6, -1))
    expected = [f"got type={kind} code={code} value={value}" for kind, code, value in sent]
    small = ("got type=2 code=11 ", "got type=2 code=12 ")
    followed = ("got type=1 ", "got type=2 ", "got type=3 ")
    kept = [line for line in got if line.startswith(followed) and not line.startswith(small)]
    return kept == expected


# The desktop learns nothing of the volume axis, and does get the key (300) and the wheel (404).
def volume_ignored(lines: list[str]) -> bool:
    seen = dict(line.removeprefix("libinput after ").partition(": ")[::2] for line in lines)
    controls = (("key", "300"), ("wheel", "404"))
    came = all(kind in re.findall(r"\d+", seen.get(name, "")) for name, kind in controls)
    return seen.get("volume") == "[]" and came


# What the keys of the scene bring, in order: F8 with the reader key asks for both locks.
LOCKS = [
    "Caps Lock off. Num Lock off.",
    "Caps Lock on.",
    "Caps Lock on. Num Lock off.",
    "Caps Lock off.",
    "Num Lock on.",
    "Caps Lock off. Num Lock on.",
    "Num Lock off.",
]


# Compare the result of each scene with what the user needs of it. The live image speaks English.
def verify(results: dict[str, Any]) -> list[str]:
    letter = "press a release a"
    locked = results["locks"]
    state, stopped = results["terminal_stop"]
    root_typed, root_said = results["terminal_of_root"]
    got, _ = results["wheels"]
    held_typed, held_said = results["nothing_captured"]
    without_keys = [phrase for phrase in held_said if "shortcuts are not available" in phrase]
    right = {
        "locks": [phrase.partition(" Scroll")[0] for phrase in locked if "Lock" in phrase] == LOCKS,
        "terminal_stop": "T" not in state and stopped == letter,
        "terminal_of_root": root_typed == letter and "a" in root_said,
        "wheels": turns_kept(got),
        "volume_axis": volume_ignored(results["volume_axis"]),
        "nothing_captured": len(without_keys) == 1 and held_typed == letter,
    }
    return [name for name, is_right in right.items() if not is_right]


def main() -> None:
    image, packages, binary, output = (Path(argument).resolve() for argument in sys.argv[1:5])
    output.mkdir(mode=0o700)
    extra = output / "files.iso"
    old = COMPOSITOR.parent
    rule = ROOT / "recursos/udev/90-blindtext-input.rules"
    subprocess.run(
        [
            "genisoimage",
            "-quiet",
            "-J",
            "-R",
            "-o",
            str(extra),
            "-graft-points",
            f"blindtext={binary}",
            f"debs={packages}",
            f"90-blindtext-input.rules={rule}",
            f"key-window.py={old / 'key-window.py'}",
            f"sway.conf={old / 'sway.conf'}",
            f"fake-keyboard.py={HERE / 'fake-keyboard.py'}",
        ],
        check=True,
    )
    results = {}
    with (output / "serial.log").open("w", encoding="utf-8") as transcript:
        seat = check["LiveSeat"](
            image,
            output,
            transcript,
            "",
            ("-drive", f"file={extra},format=raw,if=virtio,readonly=on"),
        )
        try:
            seat.login_serial()
            install(seat, "sway")
            start(seat, "insert")
            for scene in (
                locks,
                terminal_stop,
                terminal_of_root,
                wheels,
                volume_axis,
                nothing_captured,
            ):
                results[scene.__name__] = scene(seat)
            seat.power_off()
        finally:
            seat.guest.close(force=True)
            print("RESULTS", flush=True)
            for name, result in results.items():
                print(f"{name}: {result}", flush=True)
    wrong = verify(results)
    if wrong:
        raise SystemExit(f"these scenes failed: {wrong}")


if __name__ == "__main__":
    main()
