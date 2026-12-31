#!/usr/bin/python3
"""Abre una sesión de RemoteDesktop de mutter para que gnome headless tenga un teclado virtual.

uso: gnome-virtual-keyboard.py

Sin ningún teclado, el compositor headless no manda el foco de teclado a las ventanas y at-spi
nunca marca un objeto como enfocado. Con la sesión iniciada la ventana nueva queda activa y los
`grab_focus` de la aplicación de prueba producen cambios de foco reales. Escribe `listo` cuando la
sesión está iniciada y la mantiene hasta recibir SIGTERM o SIGINT; entonces la detiene. Con SIGUSR1
hace lo que la sonda de teclado: Escape (cierra la vista general) y Alt+Tab, que activa la ventana
que acaba de abrirse si el compositor no lo hizo solo. Con SIGUSR2 teclea letras a 12 por segundo
(cada 83 ms): ECO_TECLAS fija cuántas (por omisión 24). Avisa por la salida estándar `tecleo:
inicio`
y `tecleo: fin`.
Con TECLADO_ORDENES (una fifo) acepta órdenes del guion que mide, una por línea: `tecla HEX` pulsa y
suelta la tecla con ese keysym, y `teclear N MS` teclea N letras cada MS milisegundos.
Con TECLADO_EVENTOS anota en ese archivo la hora monotónica de cada tecla que manda, antes de
mandarla: `tecla n=N ns=NANOS simbolo=HEX`. Es el instante de la tecla para la medición externa.
Solo para la sesión gnome privada de las pruebas.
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
    raise RuntimeError("mutter no publicó RemoteDesktop")


def create_session(connection: Gio.DBusConnection) -> str:
    """Pide la sesión; mutter recién arrancado puede tardar en contestar, así que se repite."""
    for attempt in range(ATTEMPTS):
        try:
            return invoke(
                connection, FILE_PATH, NAME, "CreateSession", GLib.Variant("()", ())
            ).unpack()[0]
        except GLib.Error as error:
            print(f"intento {attempt + 1}: {error.message}", file=sys.stderr, flush=True)
    raise RuntimeError("mutter no creó la sesión de RemoteDesktop")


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


def activate_window(connection: Gio.DBusConnection, path_session: str) -> bool:
    """Escape y Alt+Tab; las teclas se sueltan aunque falle algo en el medio."""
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
    """manda la letra que toca y se reprograma; la última vuelta avisa que terminó."""
    item_index = typing_input["indice"]
    if item_index >= typing_input["total"]:
        print("tecleo: fin", flush=True)
        return GLib.SOURCE_REMOVE
    typing_input["indice"] = item_index + 1
    symbol = ord("a") + item_index % 26
    key_button(connection, path_session, symbol, True)
    key_button(connection, path_session, symbol, False)
    return GLib.SOURCE_CONTINUE


def start_typing(
    connection: Gio.DBusConnection,
    path_session: str,
    total: int | None = None,
    interval_ms: int | None = None,
) -> bool:
    """arranca el tecleo una sola vez, aunque lleguen varios SIGUSR2 o varias órdenes."""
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
    """lee la fifo de órdenes sin bloquear y ejecuta las líneas completas."""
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
            key_button(connection, path_session, symbol, True)
            key_button(connection, path_session, symbol, False)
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
