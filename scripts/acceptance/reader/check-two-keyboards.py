"""Try the reader's own keyboard in a Sway session of this machine, with two keyboards of `uinput`.

Usage, as root in the VM: check-two-keyboards.py READER_BINARY NEW_OUTPUT_FOLDER

It opens a real session of the user on the terminal 2, holds keys on both keyboards, unplugs one
and goes to the terminal 3, where a program of its own reads what is typed, and back. At the end it
leaves the machine on the terminal 1.
"""

import fcntl
import os
import pwd
import shutil
import struct
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

USER, UNIT, HOME_TERMINAL, OTHER_TERMINAL = "blindtext", f"two-keyboards-{os.getpid()}", 2, 3
TERMINALS = (HOME_TERMINAL, OTHER_TERMINAL)
OTHER_UNIT = f"{UNIT}-other"
PROMPTS = [f"{name}@tty{number}.service" for number in TERMINALS for name in ("getty", "autovt")]
WINDOW = Path(__file__).resolve().parents[1] / "compositors/key-window.py"
EV_SYN, EV_KEY = 0, 1
CTRL, SHIFT, INSERT = 29, 42, 110
LETTERS = {"a": 30, "s": 31, "d": 32, "t": 20, "x": 45, "y": 21}
VT_ACTIVATE, EVIOCGRAB = 0x5606, 0x40044590


def request(number: int, size: int = 4) -> int:
    return 1 << 30 | size << 16 | ord("U") << 8 | number


class Keyboard:
    """A keyboard that this program types on."""

    def __init__(self, name: str) -> None:
        self.name = name
        self.device = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        fcntl.ioctl(self.device, request(100), EV_KEY)
        for code in range(1, 128):
            fcntl.ioctl(self.device, request(101), code)
        identity = struct.pack("=4H", 3, 0x46D, 0xC52B, 1) + name.encode().ljust(80, b"\0")
        fcntl.ioctl(self.device, request(3, 92), identity + struct.pack("=I", 0))
        fcntl.ioctl(self.device, ord("U") << 8 | 1)

    def change(self, code: int, value: int) -> None:
        for event in ((EV_KEY, code, value), (EV_SYN, 0, 0)):
            os.write(self.device, struct.pack("=qqHHi", 0, 0, *event))
        time.sleep(0.12)

    def tap(self, *codes: int) -> None:
        for code in codes:
            self.change(code, 1)
        for code in reversed(codes):
            self.change(code, 0)

    def unplug(self) -> None:
        os.close(self.device)
        time.sleep(0.6)

    def path(self) -> str | None:
        return device_named(self.name)

    # Tell whether another program has this keyboard for itself.
    def is_captured(self) -> bool | None:
        device = os.open(self.path(), os.O_RDONLY | os.O_NONBLOCK)
        try:
            fcntl.ioctl(device, EVIOCGRAB, 1)
            fcntl.ioctl(device, EVIOCGRAB, 0)
            return False
        except OSError:
            return True
        finally:
            os.close(device)


# Find a device by its name, or nothing if it is not there.
def device_named(name: str) -> str | None:
    for path in map(str, Path("/sys/class/input").glob("event*/device/name")):
        if Path(path).read_text().strip() == name:
            return "/dev/input/" + path.split("/")[4]
    return None


def wait_for(condition: Callable[..., Any], seconds: int, what: str) -> None:
    limit = time.monotonic() + seconds
    while not condition():
        if time.monotonic() > limit:
            raise SystemExit(f"it did not come: {what}")
        time.sleep(0.05)


# Go to a terminal. It is asked again, because a session that ends may lose the first time.
def show_terminal(number: int) -> None:
    active = Path("/sys/class/tty/tty0/active")

    def is_shown() -> bool:
        if active.read_text(encoding="ascii").strip() == f"tty{number}":
            return True
        fcntl.ioctl(terminal, VT_ACTIVATE, number)
        return False

    with Path("/dev/tty0").open("wb", buffering=0) as terminal:
        wait_for(is_shown, 10, f"the terminal {number}")


GRANTED = []


# Let the user read the keyboards and write to uinput, as the optional rule does.
def allow(*paths: str) -> None:
    for path in ("/dev/uinput", *paths):
        before = subprocess.run(
            ["getfacl", "--absolute-names", path], check=False, capture_output=True, text=True
        )
        if before.returncode != 0 and not Path(path).exists():
            continue
        before.check_returncode()
        GRANTED.append((path, before.stdout))
        subprocess.run(["setfacl", "-m", f"u:{USER}:rw", path], check=True)


# Leave the permissions as they were. A device that is not there any more has none.
def take_back_permissions() -> None:
    failed = []
    while GRANTED:
        path, before = GRANTED.pop()
        restored = subprocess.run(["setfacl", "--restore=-"], input=before, check=False, text=True)
        if restored.returncode != 0 and Path(path).exists():
            failed.append(path)
    if failed:
        raise SystemExit(f"the permissions of {' '.join(failed)} were not restored")


# Tell the sessions that are on the terminals of the test.
def sessions_there() -> list[Any]:
    # without an answer nobody knows whose terminal it is
    sessions = subprocess.run(
        ["loginctl", "--no-legend", "list-sessions"], check=True, capture_output=True, text=True
    )
    names = {f"tty{number}" for number in TERMINALS}
    return [line.split()[0] for line in sessions.stdout.splitlines() if names & set(line.split())]


# Remember the session that our unit opened, by the process that leads it.
def remember_session() -> None:
    def leads(session: str) -> bool:
        shown = subprocess.run(
            ["loginctl", "show-session", session, "-p", "Leader", "--value"],
            check=False,
            capture_output=True,
            text=True,
        )
        unit = subprocess.run(
            ["systemctl", "show", UNIT, "-p", "MainPID", "--value"],
            check=False,
            capture_output=True,
            text=True,
        )
        return shown.stdout.strip() not in ("", "0") and shown.stdout == unit.stdout

    def is_there() -> bool:
        SESSIONS[:] = [session for session in sessions_there() if leads(session)]
        return bool(SESSIONS)

    wait_for(is_there, 10, "the session of the test")


# Never take a terminal or a unit that somebody else uses.
def refuse_busy_terminal() -> None:
    is_active = (
        subprocess.run(["systemctl", "is-active", "--quiet", UNIT], check=False).returncode == 0
    )
    if is_active or sessions_there():
        raise SystemExit(f"tty{HOME_TERMINAL} or tty{OTHER_TERMINAL} is in use")
    # a program may be there without a session
    for number in TERMINALS:
        command = ["fuser", f"/dev/tty{number}"]
        users = subprocess.run(command, check=False, capture_output=True, text=True)
        processes = users.stdout.split()
        names = {Path(f"/proc/{process}/comm").read_text().strip() for process in processes}
        if names - {"agetty", "systemd-logind", "systemd"}:
            raise SystemExit(f"tty{number} is in use by {names}")


# Read what is typed on the other terminal with a program of ours: no key goes to anybody else.
def take_other_terminal(output: Path) -> Path:
    typed = output / "other.txt"
    subprocess.run(
        [
            "systemd-run",
            "--quiet",
            f"--unit={OTHER_UNIT}",
            "-p",
            f"TTYPath=/dev/tty{OTHER_TERMINAL}",
            "-p",
            "StandardInput=tty-force",
            "-p",
            "TTYReset=yes",
            "/bin/sh",
            "-c",
            'stty raw -echo; : >"$1"; exec cat >>"$1"',
            "sh",
            str(typed),
        ],
        check=True,
    )
    CREATED.append(OTHER_UNIT)

    def is_ours() -> bool:
        command = ["fuser", f"/dev/tty{OTHER_TERMINAL}"]
        users = subprocess.run(command, check=False, capture_output=True, text=True)
        shown = subprocess.run(
            ["systemctl", "show", OTHER_UNIT, "-p", "MainPID", "--value"],
            check=False,
            capture_output=True,
            text=True,
        )
        return typed.exists() and shown.stdout.strip() in users.stdout.split()

    wait_for(is_ours, 10, "the program of the other terminal")
    return typed


# Start Sway, the reader and the window on the terminal of the user.
def open_session(reader: Path, output: Path) -> None:
    config = output / "sway.conf"
    config.write_text(
        f"exec sh -c 'BLINDTEXT_REGISTRAR_DICHOS={output}/reader.speech {reader} "
        f"2>{output}/reader.log'\n"
        f"exec sh -c 'sleep 3; exec python3 {output}/key-window.py {output}/keys.log "
        f"2>{output}/window.log'\n"
    )
    session = output / "session.sh"
    session.write_text(f"""#!/bin/sh
export XDG_CURRENT_DESKTOP=sway XDG_CONFIG_HOME={output}/config
export WLR_BACKENDS=headless,libinput WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
exec dbus-run-session -- sway --config {config} >{output}/sway.log 2>&1
""")
    session.chmod(0o755)
    shutil.copy(WINDOW, output / "key-window.py")
    owner = pwd.getpwnam(USER)
    for path in (output, *output.iterdir()):
        os.chown(path, owner.pw_uid, owner.pw_gid)
    terminal = f"/dev/tty{HOME_TERMINAL}"
    # a login prompt, which starts when the terminal is shown, would keep it
    mask_prompts()
    OPENED.append(HOME_TERMINAL)
    subprocess.run(
        [
            "systemd-run",
            "--quiet",
            f"--unit={UNIT}",
            f"--uid={USER}",
            "-p",
            "PAMName=login",
            "-p",
            f"TTYPath={terminal}",
            "-p",
            "StandardInput=tty",
            "-p",
            "TTYReset=yes",
            "-E",
            "XDG_SEAT=seat0",
            "-E",
            f"XDG_VTNR={HOME_TERMINAL}",
            "-E",
            "XDG_SESSION_TYPE=wayland",
            "-E",
            "XDG_SESSION_CLASS=user",
            str(session),
        ],
        check=True,
    )
    CREATED.append(UNIT)
    remember_session()
    show_terminal(HOME_TERMINAL)


OPENED, MASKED, SESSIONS = [], [], []
# The units that systemd created for this run. One with the same name may be of somebody else.
CREATED = []


# Tell whether a login prompt is masked. Without an answer nobody knows whose it is.
def is_masked(prompt: str) -> bool:
    command = ["systemctl", "is-enabled", prompt]
    state = subprocess.run(command, check=False, capture_output=True, text=True).stdout.strip()
    if not state:
        raise SystemExit(f"the state of {prompt} is not known")
    return state.startswith("masked")


# Keep the login prompts away from the terminal, and remember the ones that were not masked before.
def mask_prompts() -> None:
    free = [prompt for prompt in PROMPTS if not is_masked(prompt)]
    MASKED.extend(free)
    if free:
        subprocess.run(["systemctl", "mask", "--quiet", "--runtime", "--now", *free], check=True)


# Copy the reader with a name of this run, so that only this one is stopped.
def own_copy(reader: Path, output: Path) -> Path:
    return Path(shutil.copy(reader, output / f"reader-{os.getpid()}"))


# End the session of the user, whose programs outlive the unit that started it. Before it was opened
# there is only the access to take back.
def close_session() -> None:
    steps = [take_back_permissions]
    if OPENED:
        steps = [stop_session, unmask_prompts, lambda: show_terminal(1), take_back_permissions]
    do_all(steps)


# Take every step although another one fails, and tell what failed.
def do_all(steps: list) -> None:
    failed = []
    for step in steps:
        try:
            step()
        except (Exception, SystemExit) as error:  # noqa: BLE001 # every step runs, and the end tells what failed
            failed.append(str(error))
    if failed:
        raise SystemExit("; ".join(failed))


# Only the session of our unit ends, because somebody else may be on that terminal by now.
def stop_session() -> None:
    if CREATED:
        subprocess.run(["systemctl", "stop", *CREATED], check=False, stderr=subprocess.DEVNULL)
    for session in SESSIONS:
        subprocess.run(
            ["systemctl", "kill", "-s", "KILL", f"session-{session}.scope"],
            check=False,
            stderr=subprocess.DEVNULL,
        )
    wait_for(has_ended, 10, "the end of the session of the test")


# Tell whether nothing of this run is left: neither its units nor its session.
def has_ended() -> bool:
    command = ["systemctl", "is-active", "--quiet"]
    active = [
        unit for unit in CREATED if subprocess.run([*command, unit], check=False).returncode == 0
    ]
    return not active and not (SESSIONS and set(SESSIONS) & set(sessions_there()))


# Give the login prompts back. One that stays masked would leave its terminal closed.
def unmask_prompts() -> None:
    if not MASKED:
        return
    subprocess.run(["systemctl", "unmask", "--quiet", "--runtime", *MASKED], check=False)
    closed = [prompt for prompt in MASKED if is_masked(prompt)]
    if closed:
        raise SystemExit(f"still masked: {' '.join(closed)}")


# What was said in each step, from the lines of the reader with their times. What came before the
# first step has no name.
def said_by_step(lines: list[str], marks: list[tuple[str, int]]) -> dict[str, list[str]]:
    said = {"": []} | {name: [] for name, _ in marks}
    for line in lines:
        at, _, text = line.partition("\t")
        said[next((name for name, start in reversed(marks) if start <= int(at)), "")].append(text)
    return said


# Compare what each key did and what was said with what they have to be.
def judge(results: dict[str, str], said: dict[str, list[str]]) -> int:
    ctrl_s = "press Control_L press s release s release Control_L"
    expected = {
        "typing": "press a release a press Shift_L press S release S release Shift_L",
        "command": "",
        "both": ctrl_s,
        "unplugged": ctrl_s,
        "elsewhere": "",
        "other": "xy",
        "return": "press d release d",
    }
    wrong = {
        name: results.get(name) for name, keys in expected.items() if results.get(name) != keys
    }
    # each letter is said in its own step, and the ones of the other terminal never
    for name, key in (("typing", "a"), ("return", "d")):
        if key not in said.get(name, []):
            wrong[f"{name} said"] = said.get(name)
    everything = [text for texts in said.values() for text in texts]
    wrong.update({key: "said" for key in "xy" if key in everything})
    print("wrong:", wrong or "nothing")
    return 1 if wrong else 0


def main() -> int:
    reader, output = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    refuse_busy_terminal()
    output.mkdir(mode=0o755)
    reader = own_copy(reader, output)
    subprocess.run(["modprobe", "uinput"], check=True)
    first, second = Keyboard("First keyboard"), Keyboard("Second keyboard")
    wait_for(lambda: first.path() and second.path(), 5, "the keyboards")
    time.sleep(0.5)
    results, marks, said = {}, [], {}
    log = output / "keys.log"

    # Do something and give what the window received meanwhile.
    def received(name: str, action: Callable[..., Any]) -> None:
        start = log.stat().st_size
        marks.append((name, time.monotonic_ns()))
        action()
        time.sleep(0.6)
        results[name] = " ".join(log.read_text()[start:].split())

    try:
        allow(*map(str, Path("/dev/input").glob("event*")))
        open_session(reader, output)
        wait_for(log.exists, 20, "the window")
        wait_for(lambda: first.is_captured() and second.is_captured(), 10, "the capture")
        time.sleep(2)
        received("typing", lambda: (first.tap(LETTERS["a"]), second.tap(SHIFT, LETTERS["s"])))
        received("command", lambda: first.tap(INSERT, LETTERS["t"]))
        # one Ctrl on each keyboard, and the second one goes up first
        received(
            "both",
            lambda: (
                first.change(CTRL, 1),
                second.change(CTRL, 1),
                second.change(CTRL, 0),
                first.tap(LETTERS["s"]),
                first.change(CTRL, 0),
            ),
        )
        received(
            "unplugged",
            lambda: (
                first.change(CTRL, 1),
                second.change(CTRL, 1),
                second.unplug(),
                first.tap(LETTERS["s"]),
                first.change(CTRL, 0),
            ),
        )
        # another terminal frees the keyboard before anyone types there
        other = take_other_terminal(output)
        start = time.monotonic()
        show_terminal(OTHER_TERMINAL)
        wait_for(lambda: not first.is_captured(), 5, "the keyboard for the other terminal")
        results["freed"] = f"{(time.monotonic() - start) * 1000:.0f} ms"
        received("elsewhere", lambda: first.tap(LETTERS["x"], LETTERS["y"]))
        results["other"] = other.read_text()
        show_terminal(HOME_TERMINAL)
        wait_for(first.is_captured, 5, "the keyboard after coming back")
        time.sleep(1)
        received("return", lambda: first.tap(LETTERS["d"]))
        # the reader writes what it said when it ends
        subprocess.run(["pkill", "-TERM", "-u", USER, "-f", f"^{reader}$"], check=False)
        speech = output / "reader.speech"
        wait_for(speech.exists, 10, "what the reader said")
        time.sleep(0.5)
        said = said_by_step(Path(f"{speech}.times").read_text().splitlines(), marks)
    finally:
        close_session()
        for name, result in results.items():
            print(f"{name}: {result}")
        print("speech:", said)
    return judge(results, said)


if __name__ == "__main__":
    sys.exit(main())
