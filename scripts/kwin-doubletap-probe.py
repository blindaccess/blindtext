#!/usr/bin/python3
"""Double tap and repetition with private kwin and processes. It does not measure latency."""

from __future__ import annotations

import os
import selectors
import stat
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

from gi.repository import Gio, GLib

NAME_GTK = "org.blindtext.KeyboardTest"
PATH_GTK = "/org/blindtext/KeyboardTest"
NAME_MONITOR = "org.gnome.Orca.KeyboardMonitor"
BUS = ("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus")
LIMIT = time.monotonic() + 35.0


def require(condition: object, correspondence: str) -> None:
    if not condition:
        raise RuntimeError(correspondence)


def deadline(greatest: float = 3.0) -> float:
    remaining = min(greatest, LIMIT - time.monotonic())
    require(remaining > 0, "the global time limit ran out")
    return remaining


def pause(seconds: float) -> None:
    require(seconds < deadline(35), "a pause outside the global time limit")
    time.sleep(seconds)


class Lines:
    def __init__(self, procedure: subprocess.Popen[bytes], accessible_label: str) -> None:
        self.procedure = procedure
        self.accessible_label = accessible_label
        self.pending = bytearray()
        self.total = 0
        os.set_blocking(procedure.stdout.fileno(), False)

    def read_from(self, greatest: float = 7.0) -> str:
        upper_bound = time.monotonic() + deadline(greatest)
        with selectors.DefaultSelector() as selector:
            selector.register(self.procedure.stdout, selectors.EVENT_READ)
            while True:
                if b"\n" in self.pending:
                    text_line, _, remainder = self.pending.partition(b"\n")
                    self.pending[:] = remainder
                    spoken_text = text_line.decode("utf-8", errors="strict").strip()
                    print(f"{self.accessible_label}: {spoken_text}", flush=True)
                    return spoken_text
                remaining = upper_bound - time.monotonic()
                require(remaining > 0, f"the reading ran out of time: {self.accessible_label}")
                require(selector.select(remaining), f"no answer of {self.accessible_label}")
                block_segment = os.read(self.procedure.stdout.fileno(), 4096)
                require(
                    block_segment,
                    f"{self.accessible_label} closed stdout, code {self.procedure.poll()}",
                )
                self.total += len(block_segment)
                require(self.total <= 65536, f"too much output of {self.accessible_label}")
                self.pending.extend(block_segment)

    def indicator(self, anticipated: str) -> None:
        upper_bound = time.monotonic() + deadline(7.0)
        while self.read_from(max(0.001, upper_bound - time.monotonic())) != anticipated:
            require(time.monotonic() < upper_bound, f"missing marker {anticipated}")


def runnable(variable: str) -> Path:
    file_path = Path(os.environ.get(variable, ""))
    require(
        file_path.is_absolute() and file_path.is_file() and os.access(file_path, os.X_OK),
        f"{variable} has to be the absolute path of a program",
    )
    return file_path


def validate_environment() -> tuple[Any, Any, Any, Any]:
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    require(
        runtime.is_absolute()
        and runtime.name == "runtime"
        and runtime.parent.name.startswith("blindtext-sesion-monitor-teclado.")
        and runtime.is_dir(),
        "the private runtime of monitor-teclado is needed",
    )
    require(bool(os.environ.get("DBUS_SESSION_BUS_ADDRESS")), "the private bus is missing")
    require(not os.environ.get("WAYLAND_SOCKET"), "an inherited WAYLAND_SOCKET is not allowed")
    socket = runtime / "blindtext-kwin"
    require(stat.S_ISSOCK(socket.stat().st_mode), "the private kwin socket is missing")
    require(
        os.environ.get("WAYLAND_DISPLAY") in ("blindtext-kwin", str(socket)),
        "WAYLAND_DISPLAY has to point to the private kwin socket",
    )
    operation_mode = os.environ.get("BLINDTEXT_PRUEBA_CAPTURA", "")
    require(
        operation_mode in ("doble-simple", "doble-rapido", "doble-lento", "repeticion"),
        "invalid scenario",
    )
    gtk = Path(
        os.environ.get(
            "BLINDTEXT_GTK_HELPER", str(Path(__file__).resolve().with_name("probe-gtk-keyboard.py"))
        )
    )
    require(gtk.is_absolute() and gtk.is_file(), "the gtk helper is missing")
    require(not (runtime / "permitir-cierre").exists(), "the gate to close is already there")
    return runtime, socket, operation_mode, gtk


def halt(procedure: subprocess.Popen[bytes] | None, object_name: str) -> None:
    if procedure is None:
        return
    if procedure.poll() is None:
        procedure.terminate()
        try:
            procedure.wait(timeout=2)
        except subprocess.TimeoutExpired:
            procedure.kill()
            procedure.wait(timeout=2)
    print(f"{object_name}: collected with code {procedure.returncode}", flush=True)


class Trial:
    """A private compositor, its injector of keys, a GTK window and the test reader."""

    def __init__(self) -> None:
        self.runtime, self.socket, self.operation_mode, self.gtk = validate_environment()
        self.probe = runnable("BLINDTEXT_SONDA_EVENTOS")
        self.injector = runnable("BLINDTEXT_INYECTOR_KWIN")
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self.helper = self.gui = self.child = None
        self.lines_helper = self.lines_child = None
        self.log_gui = None
        self.pressed_keys = set()

    def rpc(
        self, address: tuple[str, str, str], method: str, parameters: GLib.Variant | None = None
    ) -> tuple[Any, ...]:
        return self.bus.call_sync(
            *address,
            method,
            parameters,
            None,
            Gio.DBusCallFlags.NONE,
            int(deadline() * 1000),
            None,
        ).unpack()

    # Asks the bus itself something about a name.
    def ask_bus(self, method: str, object_name: str) -> bool | str | int:
        outcome = self.rpc(BUS, method, GLib.Variant("(s)", (object_name,)))
        require(len(outcome) == 1, f"invalid answer of {method}")
        return outcome[0]

    def has_name(self, object_name: str) -> bool:
        return self.ask_bus("NameHasOwner", object_name) is True

    def rpc_gtk(self, method: str) -> tuple[Any, ...]:
        return self.rpc((NAME_GTK, PATH_GTK, NAME_GTK), method)

    def prepare_gtk(self) -> None:
        require(self.rpc_gtk("Prepare") == (), "invalid answer of Prepare")

    # Waits until the window has exactly that text, and it does not change right away.
    def wait_text(self, anticipated: str) -> None:
        upper_bound = time.monotonic() + deadline()
        steady_state = None
        while time.monotonic() < upper_bound:
            require(self.gui.poll() is None, "gtk ended during the test")
            active_state, spoken_text = self.rpc_gtk("State")
            require(active_state, "gtk lost the focus")
            require(
                anticipated.startswith(spoken_text),
                f"unexpected gtk text: {spoken_text!r}, expected {anticipated!r}",
            )
            if spoken_text == anticipated:
                steady_state = steady_state or time.monotonic()
                if time.monotonic() - steady_state >= 0.05:
                    print(f"gtk checked: {spoken_text!r}", flush=True)
                    return
            else:
                steady_state = None
            pause(0.01)
        raise RuntimeError(f"gtk did not get {anticipated!r}")

    def wait_repetition_gtk(self) -> None:
        upper_bound = time.monotonic() + deadline(3.0)
        while time.monotonic() < upper_bound:
            active_state, spoken_text = self.rpc_gtk("State")
            require(
                active_state and all(letter == "b" for letter in spoken_text),
                f"gtk got text that is not of the free repetition: {spoken_text!r}",
            )
            if len(spoken_text) >= 2:
                return
            pause(0.01)
        raise RuntimeError("gtk did not repeat b while it was held")

    def check_repetition_free(self) -> None:
        # Let the already-sent events drain before the keyup and observe for longer than
        # RepeatDelay: a repeat that is still active cannot hide.
        pause(0.05)
        active_state, anticipated = self.rpc_gtk("State")
        require(active_state, "gtk lost the focus when b was released")
        require(
            len(anticipated) >= 2 and set(anticipated) == {"b"},
            f"gtk has to get only b, at least twice: {anticipated!r}",
        )
        upper_bound = time.monotonic() + deadline(0.65)
        while time.monotonic() < upper_bound:
            require(self.gui.poll() is None, "gtk ended during the test")
            active_state, spoken_text = self.rpc_gtk("State")
            require(
                active_state and spoken_text == anticipated,
                f"gtk changed after b was released: {spoken_text!r}, expected {anticipated!r}",
            )
            pause(0.01)
        print(f"gtk free and steady repetition: {anticipated!r}", flush=True)

    def inject(self, source_code: int, current_status: int) -> None:
        require(self.helper.poll() is None, "the injector ended")
        if current_status:
            self.pressed_keys.add(source_code)
        self.helper.stdin.write(f"{source_code} {current_status}\n".encode())
        self.helper.stdin.flush()
        require(
            self.lines_helper.read_from() == f"inyectado {source_code} {current_status}",
            "unexpected ack of the injection",
        )
        if not current_status:
            self.pressed_keys.discard(source_code)

    def keystroke(self, source_code: int) -> None:
        self.inject(source_code, 1)
        self.inject(source_code, 0)

    # The accessibility manager is that of the private compositor, and nobody took the keyboard.
    def check_manager(self) -> None:
        limit_manager = time.monotonic() + deadline(5)
        while not self.has_name("org.freedesktop.a11y.Manager"):
            require(
                time.monotonic() < limit_manager, "kwin did not publish an accessibility manager"
            )
            pause(0.02)
        manager = self.ask_bus("GetNameOwner", "org.freedesktop.a11y.Manager")
        require(
            manager == self.ask_bus("GetNameOwner", "org.kde.KWin"),
            "the manager is not of the private compositor",
        )
        pid = self.ask_bus("GetConnectionUnixProcessID", manager)
        require(
            pid == int(os.environ["BLINDTEXT_KWIN_PID"]),
            "the pid of the manager is not that of its own kwin",
        )
        print(f"private manager checked: {manager}, pid {pid}", flush=True)
        require(not self.has_name(NAME_MONITOR), "the name of the monitor is already taken")

    def start_injector(self) -> None:
        self.helper = subprocess.Popen(
            [str(self.injector), str(self.socket)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=None,
            close_fds=True,
        )
        self.lines_helper = Lines(self.helper, "inyector")
        require(
            self.lines_helper.read_from() == "preparado retardo 500 tasa 25",
            "repeat_info is not the private setting 500/25",
        )

    def start_gtk(self) -> None:
        self.log_gui = (self.runtime / "sonda-gtk-kwin.log").open("xb")
        self.gui = subprocess.Popen(
            ["/usr/bin/python3", str(self.gtk)],
            stdin=subprocess.DEVNULL,
            stdout=self.log_gui,
            stderr=subprocess.STDOUT,
            close_fds=True,
        )
        limit_gui = time.monotonic() + deadline(5)
        while not self.has_name(NAME_GTK):
            require(
                self.gui.poll() is None and time.monotonic() < limit_gui,
                "gtk did not publish its name",
            )
            pause(0.02)
        self.wait_object_gtk(limit_gui)
        self.wait_focus_gtk()

    # the Gtk.Application name may be published before its control object.
    def wait_object_gtk(self, limit_gui: float) -> None:
        while True:
            try:
                self.prepare_gtk()
                return
            except GLib.Error as error:
                is_missing = Gio.DBusError.get_remote_error(error) in (
                    "org.freedesktop.DBus.Error.UnknownObject",
                    "org.freedesktop.DBus.Error.UnknownMethod",
                )
                require(
                    is_missing and time.monotonic() < limit_gui, "gtk did not prepare its object"
                )
                pause(0.02)

    # the control object may be ready before the window's first map.
    def wait_focus_gtk(self) -> None:
        limit_focus = time.monotonic() + deadline(5)
        while True:
            require(self.gui.poll() is None, "gtk ended before it got the focus")
            active_state, spoken_text = self.rpc_gtk("State")
            require(spoken_text == "", "gtk started with unexpected text")
            if active_state:
                return
            require(time.monotonic() < limit_focus, "gtk did not get the first focus")
            pause(0.02)

    # A letter reaches the window before there is a reader.
    def check_typing(self) -> None:
        self.wait_text("")
        self.keystroke(30)
        self.wait_text("a")
        self.prepare_gtk()
        self.wait_text("")

    def start_reader(self) -> None:
        self.child = subprocess.Popen(
            [str(self.probe)],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            close_fds=True,
        )
        self.lines_child = Lines(self.child, "rust")
        self.lines_child.indicator("preparado")
        require(self.has_name(NAME_MONITOR), "rust did not claim the name of the monitor")

    # A single keydown per key: repeats come from the compositor.
    def check_repetition(self) -> None:
        indicator = self.lines_child.indicator
        self.inject(110, 1)
        indicator("insert abajo")
        self.inject(30, 1)
        indicator("a inicial")
        indicator("repeticion capturada")
        self.inject(30, 0)
        indicator("a arriba")
        self.inject(110, 0)
        indicator("insert arriba")
        self.wait_text("")
        self.inject(48, 1)
        indicator("b inicial")
        if os.environ.get("BLINDTEXT_REPETICION_LOCAL") == "1":
            indicator("b libre preparada")
            self.wait_repetition_gtk()
        else:
            indicator("repeticion libre")
        self.inject(48, 0)
        indicator("b libre")
        self.check_repetition_free()

    # Taps Caps Lock once or twice and then a letter. Gives the letter that reached the window.
    def check_taps(self) -> str:
        self.keystroke(1)
        pause(0.65)
        self.keystroke(58)
        first_element = time.monotonic()
        self.lines_child.indicator("caps 1")
        if self.operation_mode == "doble-rapido":
            remaining = 0.25 - (time.monotonic() - first_element)
            if remaining > 0:
                pause(remaining)
            self.keystroke(58)
            interval = time.monotonic() - first_element
            require(interval < 0.35, f"the fast interval is out of its margin: {interval:.3f}")
            print(f"fast interval seen {interval:.3f} s; it does not measure latency", flush=True)
        elif self.operation_mode == "doble-lento":
            pause(0.65)
            self.keystroke(58)
            self.lines_child.indicator("caps 2")
        self.keystroke(30)
        self.lines_child.indicator("letra recibida")
        anticipated = "A" if self.operation_mode == "doble-rapido" else "a"
        self.wait_text(anticipated)
        return anticipated

    # Lets the reader close and waits until it releases the keyboard.
    def close_reader(self, marker_shutdown: str) -> None:
        require(self.child.poll() is None, "rust ended before it was allowed to close")
        (self.runtime / "permitir-cierre").touch(exist_ok=False)
        self.lines_child.indicator(marker_shutdown)
        require(self.child.wait(timeout=deadline()) == 0, "rust ended with an error")
        require(
            not self.has_name(NAME_MONITOR), "the monitor did not release its name when it closed"
        )

    def execute(self) -> None:
        self.check_manager()
        self.start_injector()
        self.start_gtk()
        self.check_typing()
        self.start_reader()
        if self.operation_mode == "repeticion":
            self.check_repetition()
            self.close_reader("repeticion cerrada")
        else:
            anticipated = self.check_taps()
            self.close_reader("doble cerrado")
            pause(0.05)
            self.keystroke(58)
            self.keystroke(30)
            self.wait_text(anticipated + ("a" if anticipated == "A" else "A"))
        require(self.rpc_gtk("Exit") == (), "invalid answer of Exit")
        require(self.gui.wait(timeout=deadline()) == 0, "gtk ended with an error")
        print(
            f"{self.operation_mode}: raw and virtual events, GTK and the close were checked; no "
            "measurement of latency",
            flush=True,
        )

    # Releases the keys and ends its own processes. Gives what could not be done.
    def clean_up(self) -> list[str]:
        faults = []
        if self.helper is not None and self.helper.poll() is None:
            for source_code in tuple(self.pressed_keys):
                try:
                    self.helper.stdin.write(f"{source_code} 0\n".encode())
                    self.helper.stdin.flush()
                except (OSError, BrokenPipeError) as error:
                    faults.append(f"release key {source_code}: {error}")
        for procedure, object_name in (
            (self.child, "rust"),
            (self.gui, "gtk"),
            (self.helper, "inyector"),
        ):
            try:
                halt(procedure, object_name)
            except (OSError, subprocess.TimeoutExpired) as error:
                faults.append(f"cleanup {object_name}: {error}")
            for audio_channel in (procedure.stdin, procedure.stdout) if procedure else ():
                if audio_channel is not None:
                    audio_channel.close()
        if self.log_gui is not None:
            self.log_gui.close()
        return faults


def main() -> None:
    trial = Trial()
    failed = True
    try:
        trial.execute()
        failed = False
    finally:
        faults = trial.clean_up()
        if failed and trial.log_gui is not None:
            record = (trial.runtime / "sonda-gtk-kwin.log").read_text(errors="replace")
            print(record[:65536], flush=True)
        if faults:
            print("\n".join(faults), file=sys.stderr, flush=True)
    if faults:
        raise RuntimeError("the cleanup of its own processes failed")


if __name__ == "__main__":
    main()
