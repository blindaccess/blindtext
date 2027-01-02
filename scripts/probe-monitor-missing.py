#!/usr/bin/python3
"""Tests if KeyboardMonitor is available, only on a private bus."""

from __future__ import annotations

import argparse
import os
import platform
import stat
import subprocess
import sys
import time
from pathlib import Path
from typing import Any
from urllib.parse import unquote

from gi.repository import Gio, GLib

NAME_MANAGER = "org.freedesktop.a11y.Manager"
NAME_MONITOR = "org.gnome.Orca.KeyboardMonitor"
PATH_MANAGER = "/org/freedesktop/a11y/Manager"
INTERFACE_KEYBOARD = "org.freedesktop.a11y.KeyboardMonitor"
INTERFACE_FALSE = "org.blindtext.AvailabilityTest"
TIMEOUT_TOTAL = 30.0
TIMEOUT_CASE = 30.0
LIMIT_OUTPUT = 65536
# Non-compositor peers are rejected before Watch; remote errors keep framing regressions in the
# monitor's Rust tests.
CASES = ("ausente", "identidad")


def require(condition: bool, correspondence: str) -> None:
    if not condition:
        raise RuntimeError(correspondence)


def call_arguments() -> tuple[Any, Any, Any]:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binario", required=True, dest="binary")
    data = parser.parse_args()
    file_path = Path(data.binary)
    require(platform.system() == "Linux", "this test only runs on Linux")
    require(
        file_path.is_absolute() and file_path.is_file() and os.access(file_path, os.X_OK),
        "--binario has to be the absolute path of a program",
    )
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    require(
        runtime.name == "runtime"
        and runtime.parent.name.startswith("blindtext-sesion-monitor-teclado.")
        and runtime.is_dir()
        and runtime.parent.is_dir(),
        "the private runtime monitor-teclado is needed",
    )
    direction_value = os.environ.get("DBUS_SESSION_BUS_ADDRESS", "")
    require(bool(direction_value), "the private bus is missing")
    addresses = direction_value.split(";")
    require(
        len(addresses) == 1 and addresses[0].startswith("unix:path="),
        "the test bus has to use a private unix socket",
    )
    path_socket = Path(unquote(addresses[0].split(",", 1)[0].removeprefix("unix:path=")))
    try:
        runtime_real = runtime.resolve(strict=True)
        socket_real = path_socket.resolve(strict=True)
        data_socket = socket_real.stat()
    except OSError as error:
        raise RuntimeError("the socket of the private bus could not be checked") from error
    require(
        path_socket.is_absolute()
        and (
            runtime_real in socket_real.parents
            or (socket_real.parent == Path("/tmp") and socket_real.name.startswith("dbus-"))  # noqa: S108 # where dbus leaves its sockets
        )
        and stat.S_ISSOCK(data_socket.st_mode)
        and data_socket.st_uid == os.getuid(),
        "the bus has to be the unix socket that the isolated launcher created",
    )
    require(
        not os.environ.get("WAYLAND_DISPLAY") and not os.environ.get("DISPLAY"),
        "this probe must not run with a compositor or a screen",
    )
    return file_path, runtime, direction_value


def variant_empty() -> GLib.Variant:
    return GLib.Variant("()", ())


class AvailabilityProbe:
    def __init__(self, path_binary: Path, runtime: Path, direction_value: str) -> None:
        self.path_binary = path_binary
        self.runtime = runtime
        self.direction_value = direction_value
        self.connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        require(bool(self.connection.get_unique_name()), "the connection got no unique name")
        self.iteration_loop = GLib.MainLoop()
        self.startup_state = time.monotonic()
        self.upper_bound = self.startup_state + TIMEOUT_TOTAL
        self.item_index = 0
        self.operation_mode = None
        self.child = None
        self.descriptor_output = None
        self.output_result = bytearray()
        self.registration = 0
        self.name_manager_claimed = False
        self.node = None
        self.invocations_pending = []
        self.calls_no_authorized = 0
        self.connection_restored = None
        self.failure_callback = None
        self.failure = None

    def execute(self) -> None:
        GLib.timeout_add(round(TIMEOUT_TOTAL * 1000), self.expire)
        GLib.idle_add(self.start_case)
        self.iteration_loop.run()
        if self.failure is not None:
            raise RuntimeError(self.failure)
        require(
            self.item_index == len(CASES), "the cases of availability/identity were not completed"
        )
        print("absence and refusal of identity checked", flush=True)

    def expire(self) -> bool:
        self.failure = "the global time limit of 30 s ran out"
        self.iteration_loop.quit()
        return GLib.SOURCE_REMOVE

    def start_case(self) -> bool:
        if time.monotonic() >= self.upper_bound:
            self.failure = "the global time limit ran out before the next case"
            self.iteration_loop.quit()
            return GLib.SOURCE_REMOVE
        self.operation_mode = CASES[self.item_index]
        try:
            self.prepare_manager()
            environment = os.environ.copy()
            environment["BLINDTEXT_PRUEBA_DISPONIBILIDAD"] = self.operation_mode
            self.child = subprocess.Popen(
                [str(self.path_binary)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                close_fds=True,
                env=environment,
            )
            self.descriptor_output = self.child.stdout.fileno()
            os.set_blocking(self.descriptor_output, False)
            print(f"case {self.operation_mode}: started pid={self.child.pid}", flush=True)
            GLib.timeout_add(10, self.check_child)
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            self.failure = f"case {self.operation_mode}: {error!r}"
            self.iteration_loop.quit()
        return GLib.SOURCE_REMOVE

    def prepare_manager(self) -> None:
        if self.operation_mode == "ausente":
            response = self.connection.call_sync(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                GLib.Variant("(s)", (NAME_MANAGER,)),
                GLib.VariantType.new("(b)"),
                Gio.DBusCallFlags.NONE,
                1000,
                None,
            )
            require(response.unpack() == (False,), "org.freedesktop.a11y.Manager is not absent")
            return
        if self.operation_mode == "sin-interfaz":
            xml = (
                '<node><interface name="org.blindtext.AvailabilityTest">'
                '<method name="Dummy"/></interface></node>'
            )
        else:
            xml = (
                '<node><interface name="org.freedesktop.a11y.KeyboardMonitor">'
                # without them the bus would refuse these calls before anybody could count them
                '<method name="WatchKeyboard"/><method name="GrabKeyboard"/>'
                '<method name="SetKeyGrabs"><arg type="au" direction="in"/>'
                '<arg type="a(uu)" direction="in"/>'
                "</method></interface></node>"
            )
        self.node = Gio.DBusNodeInfo.new_for_xml(xml)
        self.registration = self.connection.register_object(
            PATH_MANAGER, self.node.interfaces[0], self.call, None, None
        )
        require(self.registration != 0, "the fake manager object could not be exported")
        response = self.connection.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            GLib.Variant("(su)", (NAME_MANAGER, 0)),
            GLib.VariantType.new("(u)"),
            Gio.DBusCallFlags.NONE,
            1000,
            None,
        )
        source_code = response.unpack()[0]
        require(source_code == 1, f"RequestName gave {source_code}, not the primary owner")
        self.name_manager_claimed = True

    def call(  # noqa: PLR0913 # GDBus gives these parameters
        self,
        connection: Gio.DBusConnection,
        sender: str,
        file_path: str,
        interface: str,
        method: str,
        parameters: GLib.Variant,
        invocation: Gio.DBusMethodInvocation,
    ) -> None:
        if self.operation_mode == "identidad":
            self.calls_no_authorized += 1
            invocation.return_value(variant_empty())
            return
        if interface != INTERFACE_KEYBOARD or method != "WatchKeyboard":
            invocation.return_dbus_error(
                "org.freedesktop.DBus.Error.UnknownMethod", "unexpected method in the probe"
            )
            return
        if self.operation_mode == "negado":
            invocation.return_dbus_error(
                "org.freedesktop.DBus.Error.AccessDenied", "denied by the private probe"
            )
        elif self.operation_mode == "plazo":
            self.invocations_pending.append(invocation)
        elif self.operation_mode == "remitente":
            self.invocations_pending.append(invocation)
            try:
                self.send_response_of_other_sender(invocation)
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                self.failure_callback = (
                    f"the answer with another sender could not be sent: {error!r}"
                )
                self.failure = self.failure_callback
                self.iteration_loop.quit()
        else:
            invocation.return_value(variant_empty())

    def send_response_of_other_sender(self, invocation: Gio.DBusMethodInvocation) -> None:
        if self.connection_restored is None:
            flags = (
                Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
                | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
            )
            self.connection_restored = Gio.DBusConnection.new_for_address_sync(
                self.direction_value, flags, None, None
            )
        call = invocation.get_message()
        correspondence = Gio.DBusMessage.new_method_reply(call)
        correspondence.set_destination(invocation.get_sender())
        require(
            correspondence.get_reply_serial() == call.get_serial()
            and correspondence.get_destination() == invocation.get_sender(),
            "the spurious answer does not keep the serial and the destination of Rust",
        )
        correspondence.set_body(variant_empty())
        delivered_message = self.connection_restored.send_message(
            correspondence, Gio.DBusSendMessageFlags.NONE
        )
        enqueued = (
            delivered_message[0] if isinstance(delivered_message, tuple) else delivered_message
        )
        require(bool(enqueued), "GIO did not queue the answer of another sender")

    def drain_output(self) -> None:
        if self.descriptor_output is None:
            return
        while True:
            try:
                block_segment = os.read(self.descriptor_output, 4096)
            except BlockingIOError:
                return
            if not block_segment:
                return
            self.output_result.extend(block_segment)
            require(len(self.output_result) <= LIMIT_OUTPUT, "the output of Rust went over 64 KiB")

    def check_child(self) -> bool:
        try:
            self.drain_output()
            if self.failure_callback is not None:
                self.failure = self.failure_callback
                self.iteration_loop.quit()
                return GLib.SOURCE_REMOVE
            if self.child.poll() is None:
                if time.monotonic() >= min(self.upper_bound, self.startup_state + TIMEOUT_CASE):
                    self.failure = f"case {self.operation_mode}: the program did not end in time"
                    self.iteration_loop.quit()
                    return GLib.SOURCE_REMOVE
                return GLib.SOURCE_CONTINUE
            self.drain_output()
            self.finish_case()
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            self.failure = f"case {self.operation_mode}: {error!r}"
            self.iteration_loop.quit()
        return GLib.SOURCE_REMOVE

    def finish_case(self) -> None:
        self.child.stdout.close()
        self.descriptor_output = None
        spoken_text = self.output_result.decode("utf-8", errors="replace")
        indicator = f"monitor rechazado: {self.operation_mode}"
        require(
            self.child.returncode == 0,
            f"the program ended with code {self.child.returncode}: {spoken_text[-2000:]}",
        )
        require(
            indicator in spoken_text.splitlines(), f"missing {indicator!r}: {spoken_text[-2000:]}"
        )
        if self.operation_mode == "identidad":
            print("fake peer without Watch/Set/Grab; the real bus gives the PID/UID", flush=True)
        if self.operation_mode == "plazo":
            # the time ran out while this answer was held, and not before the question
            require(
                len(self.invocations_pending) == 1,
                f"{len(self.invocations_pending)} calls were held, and not one",
            )
        print(f"case {self.operation_mode}: {indicator}", flush=True)
        self.require_name_monitor_free()
        if self.operation_mode == "identidad":
            self.drain_calls(self.child.pid)
            require(
                self.calls_no_authorized == 0,
                "the fake peer got calls before the identity was refused",
            )
        self.clear_manager()
        self.invocations_pending.clear()
        self.node = None
        self.output_result.clear()
        self.child = None
        self.descriptor_output = None
        self.item_index += 1
        if self.item_index == len(CASES):
            self.iteration_loop.quit()
        else:
            GLib.idle_add(self.start_case)

    def ask_bus(self, method: str, argument: object, reply: str) -> list[str] | int:
        response = self.connection.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            method,
            argument,
            GLib.VariantType.new(reply),
            Gio.DBusCallFlags.NONE,
            500,
            None,
        )
        return response.unpack()[0]

    # The bus delivers the calls of the child before it says that it is gone, and then they count.
    def drain_calls(self, child_pid: int) -> None:
        upper_bound = min(self.upper_bound, time.monotonic() + 2.0)
        while self.is_connected(child_pid):
            require(time.monotonic() < upper_bound, "the bus did not let go of the child in 2 s")
            time.sleep(0.01)
        context = self.iteration_loop.get_context()
        while context.iteration(False):
            pass

    # Tells if a connection of the bus is still of that process.
    def is_connected(self, process: int) -> bool:
        for name in self.ask_bus("ListNames", None, "(as)"):
            if not name.startswith(":"):
                continue
            owner = GLib.Variant("(s)", (name,))
            try:
                if self.ask_bus("GetConnectionUnixProcessID", owner, "(u)") == process:
                    return True
            except GLib.Error:
                # a name that left is not of the child; one that did not answer may be
                if name in self.ask_bus("ListNames", None, "(as)"):
                    return True
        return False

    def require_name_monitor_free(self) -> None:
        upper_bound = min(self.upper_bound, time.monotonic() + 2.0)
        while time.monotonic() < upper_bound:
            remaining_ms = int((upper_bound - time.monotonic()) * 1000)
            if remaining_ms <= 0:
                break
            response = self.connection.call_sync(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                GLib.Variant("(s)", (NAME_MONITOR,)),
                GLib.VariantType.new("(b)"),
                Gio.DBusCallFlags.NONE,
                min(500, remaining_ms),
                None,
            )
            input_values = response.unpack()
            require(
                len(input_values) == 1 and type(input_values[0]) is bool,
                "NameHasOwner gave no bool",
            )
            if not input_values[0]:
                return
            time.sleep(0.01)
        raise RuntimeError("the program did not release org.gnome.Orca.KeyboardMonitor in 2 s")

    def clear_manager(self) -> None:
        if self.registration:
            self.connection.unregister_object(self.registration)
            self.registration = 0
        if self.name_manager_claimed:
            response = self.connection.call_sync(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "ReleaseName",
                GLib.Variant("(s)", (NAME_MANAGER,)),
                GLib.VariantType.new("(u)"),
                Gio.DBusCallFlags.NONE,
                1000,
                None,
            )
            require(response.unpack()[0] == 1, "ReleaseName did not release the fake manager")
            self.name_manager_claimed = False

    def clean_up(self) -> list[Any]:
        failures = []
        if self.child is not None and self.child.poll() is None:
            self.child.terminate()
            try:
                self.child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.child.kill()
                try:
                    self.child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    failures.append("the Rust child did not end after terminate+kill")
        if self.child is not None and self.child.stdout is not None:
            try:
                self.drain_output()
                self.child.stdout.close()
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                failures.append(f"closing stdout: {error!r}")
        try:
            self.clear_manager()
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            failures.append(f"cleanup of the manager: {error!r}")
        self.invocations_pending.clear()
        for failure in failures:
            print(f"error of the cleanup: {failure}", file=sys.stderr, flush=True)
        return failures


def main() -> int:
    path_binary, runtime, direction_value = call_arguments()
    probe = AvailabilityProbe(path_binary, runtime, direction_value)
    failure = None
    try:
        probe.execute()
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        failure = error
    failures_cleanup = probe.clean_up()
    if failure is not None:
        print(f"error: {failure}", file=sys.stderr, flush=True)
        return 1
    if failures_cleanup:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
