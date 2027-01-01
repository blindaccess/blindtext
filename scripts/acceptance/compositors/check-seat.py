"""Check reader continuity across GNOME locking, using a disposable live guest."""

import re
import shlex
import socket
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, TextIO

import pexpect

# What is said before the lock, in its password field and after it.
LOCK_PHRASES = ("Check before lock", "password field, editable", "Check after unlock")


# The password may not be said whole or letter by letter until the end. Nothing else is typed then.
def refuse_password(said: str, password: str) -> None:
    lines = [line.rpartition("\t")[2].strip().lower() for line in said.splitlines()]
    words = [re.findall(r"[^\W_]+", line) for line in lines]
    start = next((i for i, line in enumerate(lines) if "check before lock" in line), 0)
    letters = [line for line in lines[start:] if len(line) == 1 and line in password]
    # each letter may come in its own phrase, with other words around it
    spelled = "".join(word for line in words[start:] for word in line if len(word) == 1)
    if letters or password in spelled or any(password in line for line in words):
        raise SystemExit(f"the password was heard: {letters or said}")


# A check that Python never leaves out.
def require(condition: bool, detail: str) -> None:
    if not condition:
        raise SystemExit(f"it did not work: {detail}")


# The process of the reader, its run and how many times the service started it again.
def run_of(owner: str) -> dict[str, str]:
    lines = [line.partition("=") for line in owner.splitlines()]
    run = {
        name: value
        for name, _, value in lines
        if name in ("MainPID", "NRestarts", "InvocationID") and value
    }
    require(len(run) == 3, f"the run of the reader is not known: {owner}")
    return run


class LiveSeat:
    """Drive the real guest through its serial console and virtual keyboard."""

    # Open the serial console and a private monitor socket.
    def __init__(
        self,
        image: Path,
        output: Path,
        transcript: TextIO,
        boot_options: str = "",
        devices: tuple[Any, ...] = (),
    ) -> None:
        self.monitor = output / "monitor.sock"
        self.marker = 0
        arguments = [
            "-n",
            "qemu-system-x86_64",
            "-enable-kvm",
            "-cpu",
            "host",
            "-m",
            "2048",
            "-smp",
            "2",
            "-display",
            "none",
            "-device",
            "virtio-vga",
            "-serial",
            "stdio",
            "-monitor",
            f"unix:{self.monitor},server=on,wait=off",
            "-nic",
            "none",
            "-no-reboot",
            "-cdrom",
            str(image / "live-image-amd64.hybrid.iso"),
            "-kernel",
            str(image / "binary/live/vmlinuz"),
            "-initrd",
            str(image / "binary/live/initrd.img"),
            "-append",
            f"boot=live components console=ttyS0 {boot_options}",
            "-audiodev",
            f"wav,id=audio,path={output / 'seat.wav'}",
            "-device",
            "ich9-intel-hda",
            "-device",
            "hda-output,audiodev=audio",
            *devices,
        ]
        # Keep the messages of the virtual machine out of the serial console.
        separate = 'log=$1; shift; exec sudo "$@" 2>>"$log"'
        self.guest = pexpect.spawn(
            "sh",
            ["-c", separate, "sh", str(output / "qemu.log"), *arguments],
            encoding="utf-8",
            codec_errors="replace",
            timeout=120,
        )
        self.guest.logfile_read = transcript

    # Open the serial console without altering the graphical login.
    def login_serial(self) -> None:
        self.guest.expect("login:")
        self.guest.sendline("user")
        self.guest.expect("Password:")
        self.guest.sendline("live")
        self.guest.expect(r"\$ ")
        self.command(
            "stty cols 240 -echo; "
            "export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus; "
            'until_check() { for i in $(seq 1 45); do "$@" && return; sleep 1; done; return 1; }'
        )
        subprocess.run(["sudo", "-n", "chmod", "a+rw", str(self.monitor)], check=True)

    # Identify the active Wayland session and wait for its reader.
    def boot(self) -> None:
        self.login_serial()
        self.command("until_check systemctl --user is-active --quiet blindtext.service")
        info = self.command(
            "seat=$(loginctl show-seat seat0 -p ActiveSession --value); "
            'loginctl show-session "$seat" -p Name -p Type -p Class -p Active'
        )
        seat = {"Name=user", "Type=wayland", "Class=user", "Active=yes"}
        require(seat <= set(info.splitlines()), info)
        self.key("esc")

    # Run one guest command and check the status on the serial console.
    def command(self, command: str) -> str:
        self.marker += 1
        marker = f"SEAT_RESULT_{self.marker}:"
        self.guest.sendline(f"{command}; printf '\\n{marker}%s\\n' \"$?\"")
        self.guest.expect(rf"\r+\n{marker}([0-9]+)\r+\n", timeout=65)
        result = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", self.guest.before)
        result = result.replace("\r", "").strip()
        print(result, flush=True)
        require(self.guest.match.group(1) == "0", command)
        return result

    # Send ordinary keyboard events to the graphical session.
    def key(self, key: str) -> None:
        with socket.socket(socket.AF_UNIX) as connection:
            connection.settimeout(3)
            connection.connect(str(self.monitor))
            connection.recv(4096)
            connection.sendall(f"sendkey {key}\n".encode())
            time.sleep(0.2)

    # Send a speech probe through the active reader's session bus.
    def speech_probe(self, phrase: str) -> None:
        result = self.command(
            "gdbus call --session --timeout 3 --dest ar.blindtext.Reader "
            "--object-path /ar/blindtext/Reader/Speech "
            f"--method ar.blindtext.Reader.Speech.PresentMessage {shlex.quote(phrase)}"
        )
        require("(true,)" in result, result)
        time.sleep(2)

    # Compare the sole user reader with systemd's current service owner.
    def owner(self) -> str:
        return self.command(
            "until_check systemctl --user is-active --quiet blindtext.service && "
            "systemctl --user show blindtext.service "
            "-p ActiveState -p MainPID -p NRestarts -p InvocationID && "
            'pgrep -af -u "$(id -u)" "^/usr/local/bin/blindtext( |$)" && '
            "reader_pid=$(systemctl --user show blindtext.service -p MainPID --value) && "
            'test "$(pgrep -f -u "$(id -u)" "^/usr/local/bin/blindtext( |$)")" = "$reader_pid" && '
            '! pgrep -x -u "$(id -u)" orca'
        )

    # Lock and authenticate through GNOME while tracking one reader process.
    def check_profile(self, profile: str, preference: str) -> None:
        speech = f"/tmp/seat-{profile}.speech"  # noqa: S108 # a path inside a private machine
        self.command(
            f"systemctl --user set-environment BLINDTEXT_REGISTRAR_DICHOS={speech} && "
            f"blindtext config poner tecla-lector {preference} && "
            "systemctl --user restart blindtext.service && "
            "gsettings set org.gnome.desktop.screensaver lock-enabled true"
        )
        print(f"Before lock, {profile}", flush=True)
        before = run_of(self.owner())
        self.speech_probe("Check before lock")
        self.command(
            'lock_state() { test "$(loginctl show-session "$seat" -p LockedHint --value)" = '
            '"$1"; }; '
            'loginctl lock-session "$seat" && until_check lock_state yes && '
            'loginctl show-session "$seat" -p LockedHint'
        )
        self.key("ret")
        self.key("tab")
        for key in ("esc", "ret", "ctrl-a", "l", "i", "v", "e", "ret"):
            self.key(key)
        self.command('until_check lock_state no && loginctl show-session "$seat" -p LockedHint')
        print(f"After unlock, {profile}", flush=True)
        after = run_of(self.owner())
        require(before == after, f"the reader was another one: {before}, {after}")
        self.speech_probe("Check after unlock")
        sayings = self.command(f"systemctl --user stop blindtext.service && cat {speech}")
        places = [sayings.find(words) for words in LOCK_PHRASES]
        if places != sorted(places) or places[0] < 0:
            raise SystemExit(f"the field of the password was not said while locked: {sayings}")
        refuse_password(sayings, "live")
        print(f"Profile passed: {profile}", flush=True)

    # Power off the guest. The system waits a minute and a half for a session that does not end.
    def power_off(self) -> None:
        self.guest.sendline("sudo poweroff")
        if self.guest.expect([pexpect.EOF, "press ENTER to continue:"], timeout=120) == 1:
            self.guest.sendline("")
            self.guest.expect(pexpect.EOF, timeout=30)


# Test both configured reader keys in the same isolated seat.
def main() -> None:
    image = Path(sys.argv[1]).resolve()
    output = Path(sys.argv[2]).resolve()
    output.mkdir(mode=0o700)
    with (output / "serial.log").open("w", encoding="utf-8") as transcript:
        seat = LiveSeat(image, output, transcript)
        try:
            seat.boot()
            seat.check_profile("insert", "insert")
            seat.check_profile("caps", "bloqueo-mayusculas")
            seat.power_off()
        finally:
            seat.guest.close(force=True)


if __name__ == "__main__":
    main()
