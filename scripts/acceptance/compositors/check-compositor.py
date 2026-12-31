"""Drive the reader with a physical keyboard in a session without a keyboard interface.

Usage: check-compositor.py sway|hyprland|xfce LIVE_IMAGE PACKAGES READER_BINARY NEW_OUTPUT_FOLDER
"""

import runpy
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Protocol

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SEAT = HERE / "check-seat.py"


class Seat(Protocol):
    """What the scenes use of the virtual machine."""

    # Run one guest command and give what it wrote.
    def command(self, command: str) -> str: ...

    # Send a key through the monitor of the machine.
    def key(self, key: str) -> None: ...


LiveSeat = runpy.run_path(str(SEAT))["LiveSeat"]
KEYS, SPEECH = "/tmp/keys.log", "/tmp/reader.speech"  # noqa: S108 # a path inside a private machine
OWNER = (
    "gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus "
    "--method org.freedesktop.DBus.GetConnectionUnixProcessID {}"
)
MANAGER, READER = (
    OWNER.format("org.freedesktop.a11y.Manager"),
    OWNER.format("org.gnome.Orca.KeyboardMonitor"),
)
COMPOSITORS = {
    "sway": {
        "start": "env WLR_RENDERER=pixman sway --config /mnt/new/sway.conf",
        "client": "swaymsg -s $(ls $XDG_RUNTIME_DIR/sway-ipc.*)",
        "spanish": "input type:keyboard xkb_layout es",
        "launch": "exec blindtext",
    },
    "hyprland": {
        "start": "Hyprland --config /mnt/new/hyprland.conf",
        "client": "HYPRLAND_INSTANCE_SIGNATURE=$(ls -t $XDG_RUNTIME_DIR/hypr | head -n 1) hyprctl",
        "spanish": "keyword input:kb_layout es",
        "launch": "dispatch exec blindtext",
    },
    "xfce": {
        "start": "sh /mnt/new/xfce.sh",
        "sessions": "xsessions",
        "client": (
            "env $(systemctl --user show-environment | grep -E "
            "'^(DISPLAY|XAUTHORITY|XDG_CURRENT_DESKTOP)=')"
        ),
        "spanish": "setxkbmap -layout es",
        # the console of the check logged in before it had the group of the keyboards
        "launch": "systemd-run --user --quiet sh -c 'exec blindtext'",
    },
}


# Install the compositor, the reader and the optional rule, and log in again.
def install(seat: Seat, name: str) -> None:
    seat.command(
        "systemctl --user stop blindtext.service; systemctl --user mask blindtext.service; "
        "sudo -n mkdir -p /mnt/new && sudo -n mount -o ro /dev/vda /mnt/new; "
        "sudo -n install -m 755 /mnt/new/blindtext /usr/local/bin/blindtext; "
        "sudo -n sh -c 'dpkg -i /mnt/new/debs/*.deb' 2>&1 | grep -iE '^(dpkg: "
        "error|errors)' -A 4; true"
    )
    seat.command(
        "sudo -n groupadd -r blindtext; sudo -n usermod -aG blindtext user; "
        "sudo -n cp /mnt/new/90-blindtext-input.rules /etc/udev/rules.d/; sudo -n modprobe uinput; "
        "sudo -n udevadm control --reload; sudo -n udevadm trigger; sudo -n udevadm settle; "
        "ls -l /dev/uinput /dev/input/event*"
    )
    start = COMPOSITORS[name]["start"]
    sessions = COMPOSITORS[name].get("sessions", "wayland-sessions")
    seat.command(
        f"printf '[Desktop Entry]\\nName=Check\\nExec={start}\\nType=Application\\n"
        f"DesktopNames={name}\\n' | sudo -n tee /usr/share/{sessions}/check.desktop; "
        "printf '[User]\\nSession=check\\nSystemAccount=false\\n' | "
        "sudo -n tee /var/lib/AccountsService/users/user"
    )
    # GNOME's session manager outlives the first session, and Xfce refuses to start next to it.
    seat.command("sudo -n systemctl stop gdm user@1000; sudo -n systemctl start user@1000; sleep 2")


# Start the session and wait until the reader uses its own interface.
def start(seat: Seat, preference: str) -> None:
    seat.command(
        f"rm -f {KEYS} {SPEECH}; blindtext config poner tecla-lector {preference}; "
        "sudo -n sh -c 'rm -f /run/gdm3/*once*; systemctl restart accounts-daemon gdm'; sleep 6; "
        f"until_check {READER} 2>/dev/null; until_check test -e {KEYS}; sleep 4; {MANAGER}; "
        "pgrep -af '^blindtext'; "
        "ls -l /dev/$(cat /sys/class/tty/tty0/active)"
    )


# Press some keys and return those that reached the application.
def step(seat: Seat, label: str, *keys: str) -> str:
    seat.command(f": > {KEYS}")
    for key in keys:
        seat.key(key)
    time.sleep(1.5)
    said = seat.command(f"echo '{label}:' $(cat {KEYS})")
    return said.splitlines()[-1].partition(":")[2].strip()


# The number of the terminal that is seen.
def active_terminal(seat: object) -> str:
    shown = seat.command("cat /sys/class/tty/tty0/active").splitlines()[-1]
    return shown.strip().removeprefix("tty")


# Check typing, commands, both layouts, another terminal and a sudden end.
def check_profile(seat: Seat, name: str, preference: str, modifier: str) -> dict[str, Any]:
    compositor = COMPOSITORS[name]
    start(seat, preference)
    results = {
        "typing": step(seat, "typing", "a", "shift-b"),
        "command": step(seat, "command", f"{modifier}-t"),
        "after": step(seat, "after", "c"),
        "double": step(seat, "double", modifier, modifier),
        "keypad": step(seat, "keypad", "num_lock", "kp_1", "num_lock", "kp_1"),
    }
    # The second tap of Caps Lock reached the application, so undo its lock.
    if modifier == "caps_lock":
        step(seat, "unlock", modifier, modifier)
    # Two layouts and the key that changes between them.
    results["toggle"] = step(seat, "toggle", "meta_l-spc", "semicolon", "meta_l-spc", "semicolon")
    seat.command(f"{compositor['client']} {compositor['spanish']}")
    results["layout"] = step(seat, "layout", "semicolon", f"{modifier}-t")
    home = active_terminal(seat)
    seat.key("ctrl-alt-f4")
    results["terminal"] = step(seat, "terminal", "x", "y")
    results["left"] = active_terminal(seat)
    seat.key(f"ctrl-alt-f{home}")
    seat.command("sleep 2")
    results["home"] = (home, active_terminal(seat))
    results["return"] = step(seat, "return", "d", f"{modifier}-t")
    results["speech"] = seat.command(
        f"pkill -TERM -x -f blindtext; until_check test -s {SPEECH}; cut -f2 {SPEECH}"
    )
    # the second reader has to be there and to take a key, or its end would show nothing
    seat.command(f"{compositor['client']} {compositor['launch']}; until_check {READER} && sleep 2")
    results["captured"] = step(seat, "captured", f"{modifier}-t")
    seat.command(f"{READER} && pkill -KILL -x -f blindtext && sleep 1 && ! pgrep -x -f blindtext")
    results["killed"] = step(seat, "killed", "e")
    return results


# The actions with their keys, in order.
def pairs(record: str) -> list[tuple[str, str]]:
    words = record.split()
    return list(zip(words[::2], words[1::2]))


# Compare what reached the application with what each key must do.
def verify(results: dict[str, Any], modifier: str) -> dict[str, Any]:
    named = "Insert" if modifier == "insert" else "Caps_Lock"
    expected = {
        "typing": "press a release a press Shift_L press B release B release Shift_L",
        "command": "",
        "after": "press c release c",
        "double": f"press {named} release {named}",
        "layout": "press ntilde release ntilde",
        "return": "press d release d",
        "captured": "",
        "killed": "press e release e",
        # another terminal has its own keys, and the window behind it gets none
        "terminal": "",
    }
    wrong = {label: results[label] for label, text in expected.items() if results[label] != text}
    letters = [key for key in pairs(results["toggle"]) if key[1] in ("ntilde", "semicolon")]
    actions = ("press", "release")
    if letters != [(action, key) for key in ("ntilde", "semicolon") for action in actions]:
        wrong["toggle"] = results["toggle"]
    home, back = results["home"]
    if results["left"] != "4" or home != back or home == "4":
        wrong["terminals"] = (results["left"], results["home"])
    said = results["speech"].splitlines()
    wrong.update({word: "not said" for word in ("a", "c", "ñ", "d") if word not in said})
    wrong.update({word: "said" for word in ("x", "y") if word in said})
    # each key goes down and up, with the lock and without it, whichever of both comes first
    keypad = [key for key in pairs(results["keypad"]) if key[1] in ("KP_1", "KP_End")]
    if keypad not in [
        [(action, key) for key in order for action in ("press", "release")]
        for order in (("KP_1", "KP_End"), ("KP_End", "KP_1"))
    ]:
        wrong["keypad"] = results["keypad"]
    return wrong


def main() -> None:
    name = sys.argv[1]
    image, packages, binary, output = (Path(argument).resolve() for argument in sys.argv[2:6])
    output.mkdir(mode=0o700)
    extra = output / "files.iso"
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
            f"90-blindtext-input.rules={ROOT / 'recursos' / 'udev' / '90-blindtext-input.rules'}",
            f"key-window.py={HERE / 'key-window.py'}",
            f"sway.conf={HERE / 'sway.conf'}",
            f"xfce.sh={HERE / 'xfce.sh'}",
            f"hyprland.conf={HERE / 'hyprland.conf'}",
        ],
        check=True,
    )
    with (output / "serial.log").open("w", encoding="utf-8") as transcript:
        seat = LiveSeat(
            image,
            output,
            transcript,
            "",
            ("-drive", f"file={extra},format=raw,if=virtio,readonly=on"),
        )
        try:
            seat.login_serial()
            install(seat, name)
            failures = []
            for preference, modifier in (("insert", "insert"), ("bloqueo-mayusculas", "caps_lock")):
                wrong = verify(check_profile(seat, name, preference, modifier), modifier)
                print(
                    f"Profile {'failed' if wrong else 'passed'}: {preference} {wrong or ''}",
                    flush=True,
                )
                failures += wrong
            seat.power_off()
        finally:
            seat.guest.close(force=True)
    if failures:
        raise SystemExit(f"these failed: {failures}")


if __name__ == "__main__":
    main()
