#!/usr/bin/python3
"""Contraste de mapa Wayland y XKB con GDK, solo dentro del lanzador privado."""

import contextlib
import hashlib
import os
import re
import selectors
import subprocess
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from gi.repository import Gio, GLib

BASE = Path(__file__).resolve().parent
BINARIO = Path(os.environ["BLINDTEXT_BINARIO_XKB"])
RUNTIME = Path(os.environ["XDG_RUNTIME_DIR"]).resolve()


def exigir(condicion: object, detalle: object) -> None:
    """Corta la prueba cuando algo no es como tiene que ser."""
    if not condicion:
        raise SystemExit(f"no coincide: {detalle}")


exigir(
    RUNTIME.name == "runtime"
    and RUNTIME.parent.name.startswith("blindtext-sesion-monitor-teclado.")
    and Path(os.environ["XDG_CONFIG_HOME"]).resolve().parent == RUNTIME.parent
    and Path(os.environ["DCONF_PROFILE"]).resolve().parent == RUNTIME
    and os.environ["GSETTINGS_BACKEND"] == "dconf",
    "la sesión no es la privada de esta prueba",
)
LIMITE = time.monotonic() + 55
BUS = Gio.bus_get_sync(Gio.BusType.SESSION, None)
INTERFAZ = "org.gnome.Mutter.RemoteDesktop"


def rpc(
    destino: str, ruta: str, interfaz: str, metodo: str, parametros: GLib.Variant | None = None
) -> GLib.Variant:
    return BUS.call_sync(
        destino, ruta, interfaz, metodo, parametros, None, Gio.DBusCallFlags.NONE, 3000, None
    ).unpack()


def esperar_salida(proceso: subprocess.Popen[bytes], condicion: Callable[..., Any]) -> bytes:
    datos = b""
    with selectors.DefaultSelector() as selector:
        selector.register(proceso.stdout, selectors.EVENT_READ)
        while not condicion(datos):
            if time.monotonic() >= LIMITE:
                raise RuntimeError("plazo GTK: " + datos.decode(errors="replace"))
            if not selector.select(min(1, max(0, LIMITE - time.monotonic()))):
                continue
            bloque = os.read(proceso.stdout.fileno(), 4096)
            if not bloque:
                raise RuntimeError("GTK termino: " + datos.decode(errors="replace"))
            datos += bloque
            if len(datos) > 65536:
                raise RuntimeError("salida GTK excesiva")
    return datos


def detener(proceso: subprocess.Popen[bytes]) -> None:
    if proceso.poll() is None:
        proceso.terminate()
    try:
        proceso.wait(timeout=3)
    except subprocess.TimeoutExpired:
        proceso.kill()
        proceso.wait()


def inyectar(propietario: str, sesion: str, codigo: int, estado: bool) -> GLib.Variant:
    return rpc(
        propietario,
        sesion,
        INTERFAZ + ".Session",
        "NotifyKeyboardKeycode",
        GLib.Variant("(ub)", (codigo, estado)),
    )


def enfocar(propietario: str, sesion: str) -> None:
    for simbolo, abajo in [
        (65307, True),
        (65307, False),
        (65513, True),
        (65289, True),
        (65289, False),
        (65513, False),
    ]:
        rpc(
            propietario,
            sesion,
            INTERFAZ + ".Session",
            "NotifyKeyboardKeysym",
            GLib.Variant("(ub)", (simbolo, abajo)),
        )
    time.sleep(0.25)


def esperar_mapa(layout: str, esperado: int, directorio: Path) -> Path:
    for intento in range(20):
        ruta = directorio / f"mapa-{layout}-{intento}.xkb"
        subprocess.run(
            [str(BASE / "sonda-mapa-wayland"), str(ruta)],
            check=True,
            timeout=5,
            stdout=subprocess.DEVNULL,
        )
        resultado = subprocess.run(
            [str(BINARIO), str(ruta), "47", str(esperado)],
            capture_output=True,
            timeout=5,
            check=False,
        )
        if resultado.returncode == 0:
            print(resultado.stdout.decode(), end="", flush=True)
            return ruta
        if time.monotonic() >= LIMITE:
            break
        time.sleep(0.1)
    raise RuntimeError("mapa no coincide despues del cambio " + layout)


def ensayar_layout(
    layout: str,
    esperado: int,
    gtk: subprocess.Popen[bytes],
    teclado: tuple[str, str],
    directorio: Path,
) -> None:
    ajustes = Gio.Settings.new("org.gnome.desktop.input-sources")
    exigir(ajustes.set_value("sources", GLib.Variant("a(ss)", [("xkb", layout)])), layout)
    Gio.Settings.sync()
    mapa = esperar_mapa(layout, esperado, directorio)
    inyectar(*teclado, 39, True)
    inyectar(*teclado, 39, False)
    patron = rb"^(press|release)\s+hw_code=(\d+)\s+keyval=(\d+)\s+state=0x([0-9a-f]+)\s+name=(\S+)"

    def filas_prueba(datos: bytes) -> list[Any]:
        return [
            f
            for f in re.findall(patron, datos, re.MULTILINE)
            if int(f[2]) not in (65307, 65513, 65289)
        ]

    salida = esperar_salida(gtk, lambda b: len(filas_prueba(b)) >= 2)
    filas = filas_prueba(salida)
    exigir([f[0] for f in filas] == [b"press", b"release"], salida)
    exigir(
        all(int(f[1]) == 47 and int(f[2]) == esperado and int(f[3], 16) == 0 for f in filas), salida
    )
    print(f"{layout}: " + salida.decode().strip(), flush=True)
    print(f"{layout}: SHA256 " + hashlib.sha256(mapa.read_bytes()).hexdigest(), flush=True)


def ejecutar() -> None:
    directorio = Path(tempfile.mkdtemp(prefix="mapas-", dir=BASE))
    gtk = subprocess.Popen(
        ["/usr/bin/python3", "-u", str(BASE / "key_event_test.py")],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    sesion = None
    propietario = None
    try:
        esperar_salida(gtk, lambda b: b"Press keys" in b)
        propietario = rpc(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            GLib.Variant("(s)", (INTERFAZ,)),
        )[0]
        sesion = rpc(
            propietario,
            "/org/gnome/Mutter/RemoteDesktop",
            INTERFAZ,
            "CreateSession",
            GLib.Variant("()", ()),
        )[0]
        rpc(propietario, sesion, INTERFAZ + ".Session", "Start")
        enfocar(propietario, sesion)
        ensayar_layout("us", 59, gtk, (propietario, sesion), directorio)
        ensayar_layout("es", 241, gtk, (propietario, sesion), directorio)
        print(
            "mapas Wayland us/es y GDK coinciden para el mismo codigo evdev39/XKB47; grupo0 "
            "explicito",
            flush=True,
        )
    finally:
        if sesion:
            # la sesión puede haber terminado sola
            with contextlib.suppress(GLib.Error):
                inyectar(propietario, sesion, 39, False)
            with contextlib.suppress(GLib.Error):
                rpc(propietario, sesion, INTERFAZ + ".Session", "Stop")
        detener(gtk)


ejecutar()
