#!/usr/bin/python3
"""Opens a RemoteDesktop session of mutter, so a headless gnome has a virtual keyboard.

usage: gnome-virtual-keyboard.py

Without any keyboard, the headless compositor does not send the keyboard focus to the windows, and
at-spi never marks an object as focused. With the session started, the new window is active and the
`grab_focus` of the test application makes real changes of focus. It writes `listo` when the session
has started, and keeps it until SIGTERM or SIGINT, when it stops it. On SIGUSR1 it does what the
probe of the keyboard does: Escape (it closes the overview) and Alt+Tab, which activates the window
that has just opened if the compositor did not. On SIGUSR2 it types letters at 12 a second (one each
83 ms): ECO_TECLAS says how many (24 by default). It tells `tecleo: inicio` and `tecleo: fin` on the
standard output.
With TECLADO_ORDENES (a fifo) it accepts orders of the script that measures, one on each line:
`tecla HEX` presses and releases the key of that keysym, and `teclear N MS` types N letters, one
each MS milliseconds.
With TECLADO_EVENTOS it notes in that file the monotonic time of each key, before sending it:
`tecla n=N ns=NANOS simbolo=HEX`. That is the moment of the key for the external measurement.
When mutter accepted the press and the release of an order or of a letter, it notes `confirmada`.
Only for the private gnome session of the tests.
"""

from __future__ import annotations

import os
import signal
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

NAME = "org.gnome.Mutter.RemoteDesktop"
FILE_PATH = "/org/gnome/Mutter/RemoteDesktop"
TIMEOUT_MS = 8000
WAIT_NAME = 15.0
ATTEMPTS = 3
SYMBOL_ESCAPE = 0xFF1B
SYMBOL_ALT = 0xFFE9
SYMBOL_TAB = 0xFF09
# 83 ms between characters is about 12 per second.
INTERVAL_TYPING_MS = 83

typing_input = {
    "indice": 0,
    "total": int(os.environ.get("ECO_TECLAS", "24")),
    "intervalo_ms": INTERVAL_TYPING_MS,
    "activo": False,
}

# file of the time of each key sent, for external analysis.
events = None
if os.environ.get("TECLADO_EVENTOS"):
    events = Path(os.environ["TECLADO_EVENTOS"]).open("a", buffering=1, encoding="utf-8")  # noqa: SIM115 # it stays open while the program runs
keys_sent = {"n": 0}


def invoke(
    connection: Gio.DBusConnection,
    file_path: str,
    interface: str,
    method: str,
    parameters: GLib.Variant,
) -> GLib.Variant:
    return connection.call_sync(
        NAME,
        file_path,
        interface,
        method,
        parameters,
        None,
        Gio.DBusCallFlags.NONE,
        TIMEOUT_MS,
        None,
    )


def wait_name(connection: Gio.DBusConnection) -> None:
    upper_bound = time.monotonic() + WAIT_NAME
    while time.monotonic() < upper_bound:
        response = connection.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            GLib.Variant("(s)", (NAME,)),
            None,
            Gio.DBusCallFlags.NONE,
            1000,
            None,
        )
        if response.unpack()[0]:
            return
        time.sleep(0.1)
    raise RuntimeError("mutter did not publish RemoteDesktop")


def create_session(connection: Gio.DBusConnection) -> str:
    """Asks for the session again and again, because mutter may take a while to answer at first."""
    for attempt in range(ATTEMPTS):
        try:
            return invoke(
                connection, FILE_PATH, NAME, "CreateSession", GLib.Variant("()", ())
            ).unpack()[0]
        except GLib.Error as error:
            print(f"intento {attempt + 1}: {error.message}", file=sys.stderr, flush=True)
    raise RuntimeError("mutter did not create the RemoteDesktop session")


def key_button(
    connection: Gio.DBusConnection, path_session: str, symbol: int, pressed_key: bool
) -> None:
    if pressed_key and events is not None:
        keys_sent["n"] += 1
        events.write(f"tecla n={keys_sent['n']} ns={time.monotonic_ns()} simbolo={symbol}\n")
    invoke(
        connection,
        path_session,
        NAME + ".Session",
        "NotifyKeyboardKeysym",
        GLib.Variant("(ub)", (symbol, pressed_key)),
    )


def tap(connection: Gio.DBusConnection, path_session: str, symbol: int) -> None:
    """Press and release a key, and confirm it once the compositor has taken both."""
    key_button(connection, path_session, symbol, True)
    key_button(connection, path_session, symbol, False)
    if events is not None:
        events.write(f"confirmada ns={time.monotonic_ns()} simbolo={symbol}\n")


def activate_window(connection: Gio.DBusConnection, path_session: str) -> bool:
    """Escape and Alt+Tab. The keys are released even if something fails in between."""
    key_button(connection, path_session, SYMBOL_ESCAPE, True)
    key_button(connection, path_session, SYMBOL_ESCAPE, False)
    key_button(connection, path_session, SYMBOL_ALT, True)
    try:
        key_button(connection, path_session, SYMBOL_TAB, True)
        key_button(connection, path_session, SYMBOL_TAB, False)
    finally:
        key_button(connection, path_session, SYMBOL_ALT, False)
    return GLib.SOURCE_CONTINUE


def type_keys(connection: Gio.DBusConnection, path_session: str) -> bool:
    """Sends the next letter and schedules itself again. The last time tells that it ended."""
    item_index = typing_input["indice"]
    if item_index >= typing_input["total"]:
        print("tecleo: fin", flush=True)
        return GLib.SOURCE_REMOVE
    typing_input["indice"] = item_index + 1
    tap(connection, path_session, ord("a") + item_index % 26)
    return GLib.SOURCE_CONTINUE


def start_typing(
    connection: Gio.DBusConnection,
    path_session: str,
    total: int | None = None,
    interval_ms: int | None = None,
) -> bool:
    """Starts to type only once, even if several SIGUSR2 or orders come."""
    if typing_input["activo"]:
        return GLib.SOURCE_REMOVE
    typing_input["activo"] = True
    if total is not None:
        typing_input["total"] = total
    if interval_ms is not None:
        typing_input["intervalo_ms"] = interval_ms
    print(f"tecleo: inicio caracteres={typing_input['total']}", flush=True)
    if events is not None:
        events.write(
            f"tecleo: inicio ns={time.monotonic_ns()} caracteres={typing_input['total']}\n"
        )
    GLib.timeout_add(typing_input["intervalo_ms"], type_keys, connection, path_session)
    return GLib.SOURCE_REMOVE


def read_commands(
    fd: int, connection: Gio.DBusConnection, path_session: str, pending: dict[str, str]
) -> bool:
    """Reads the fifo of orders without blocking and runs the complete lines."""
    try:
        data = os.read(fd, 4096)
    except BlockingIOError:
        return GLib.SOURCE_CONTINUE
    pending["texto"] += data.decode("utf-8", "replace")
    while "\n" in pending["texto"]:
        text_line, _, pending["texto"] = pending["texto"].partition("\n")
        parts = text_line.split()
        if len(parts) == 2 and parts[0] == "tecla":
            symbol = int(parts[1], 16)
            if events is not None:
                events.write(f"orden ns={time.monotonic_ns()} tecla={symbol}\n")
            tap(connection, path_session, symbol)
        elif len(parts) == 2 and parts[0] in ("pulsar", "soltar"):
            # allows combining with a modifier: press FFE3, press FF53, release FF53, release FFE3.
            key_button(connection, path_session, int(parts[1], 16), parts[0] == "pulsar")
        elif len(parts) == 3 and parts[0] == "teclear":
            start_typing(connection, path_session, int(parts[1]), int(parts[2]))
    return GLib.SOURCE_CONTINUE


def main() -> int:
    connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    wait_name(connection)
    path_session = create_session(connection)
    invoke(connection, path_session, NAME + ".Session", "Start", GLib.Variant("()", ()))
    iteration_loop = GLib.MainLoop()
    for event_signal in (signal.SIGTERM, signal.SIGINT):
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, event_signal, iteration_loop.quit)
    GLib.unix_signal_add(
        GLib.PRIORITY_DEFAULT, signal.SIGUSR1, activate_window, connection, path_session
    )
    GLib.unix_signal_add(
        GLib.PRIORITY_DEFAULT, signal.SIGUSR2, start_typing, connection, path_session
    )
    if os.environ.get("TECLADO_ORDENES"):
        fd = os.open(os.environ["TECLADO_ORDENES"], os.O_RDONLY | os.O_NONBLOCK)
        GLib.timeout_add(10, read_commands, fd, connection, path_session, {"texto": ""})
    print("listo", flush=True)
    try:
        iteration_loop.run()
    finally:
        invoke(connection, path_session, NAME + ".Session", "Stop", GLib.Variant("()", ()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
