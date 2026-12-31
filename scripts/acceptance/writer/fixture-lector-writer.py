import contextlib
import os
import shutil
import signal
import socket
import subprocess
import tempfile
import time
from pathlib import Path
from types import FrameType
from typing import Never

import uno
from com.sun.star.connection import NoConnectException


def conectar(pipe: str) -> object:
    contexto = uno.getComponentContext()
    resolver = contexto.ServiceManager.createInstanceWithContext(
        "com.sun.star.bridge.UnoUrlResolver", contexto
    )
    limite = time.monotonic() + 30
    while True:
        try:
            return resolver.resolve(f"uno:{pipe};urp;StarOffice.ComponentContext")
        except NoConnectException:
            if time.monotonic() >= limite:
                raise
            time.sleep(0.2)


def terminar(_senal: int, _marco: FrameType | None) -> Never:
    raise SystemExit(0)


def preparar_perfil(perfil: str) -> None:
    usuario = Path(perfil) / "user"
    usuario.mkdir()
    (usuario / "registrymodifications.xcu").write_text(
        '<oor:items xmlns:oor="http://openoffice.org/2001/registry">'
        '<item oor:path="/org.openoffice.Setup/Product">'
        '<prop oor:name="WhatsNew" oor:op="fuse"><value>false</value></prop>'
        '</item><item oor:path="/org.openoffice.Office.Common/Misc">'
        '<prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop>'
        "</item></oor:items>",
        encoding="utf-8",
    )


def main() -> None:
    signal.signal(signal.SIGTERM, terminar)
    perfil = tempfile.mkdtemp(prefix="blindtext-writer-", dir=os.environ["XDG_RUNTIME_DIR"])
    preparar_perfil(perfil)
    with socket.socket() as puerto:
        puerto.bind(("127.0.0.1", 0))
        pipe = f"socket,host=127.0.0.1,port={puerto.getsockname()[1]}"
    entorno = os.environ.copy()
    entorno["SAL_USE_VCLPLUGIN"] = "gtk3"
    entorno["SAL_FORCE_ACCESSIBILITY"] = "1"
    proceso = subprocess.Popen(
        [
            "/usr/bin/soffice",
            "--writer",
            "--norestore",
            "--nodefault",
            "--nologo",
            f"-env:UserInstallation={uno.systemPathToFileUrl(perfil)}",
            f"--accept={pipe};urp;StarOffice.ServiceManager",
        ],
        env=entorno,
    )
    documento = None
    escritorio = None
    try:
        contexto = conectar(pipe)
        escritorio = contexto.ServiceManager.createInstanceWithContext(
            "com.sun.star.frame.Desktop", contexto
        )
        documento = escritorio.loadComponentFromURL("private:factory/swriter", "_blank", 0, ())
        texto = documento.Text
        texto.String = "abc"
        cursor = texto.createTextCursor()
        cursor.gotoStart(False)
        controlador = documento.CurrentController
        controlador.select(cursor)
        controlador.Frame.ComponentWindow.setFocus()
        with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as pasos:
            pasos.write(f"{time.monotonic_ns()} texto-ventana\n")
        while True:
            time.sleep(1)
    finally:
        if documento is not None:
            try:
                cursor = documento.Text.createTextCursor()
                cursor.gotoStart(False)
                cursor.goRight(1, False)
                cursor.goRight(1, True)
                print(
                    f"texto={documento.Text.String!r} peso-segundo={cursor.CharWeight}", flush=True
                )
                documento.dispose()
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                print(f"error al inspeccionar documento: {error}", flush=True)
        if escritorio is not None:
            # Writer may have ended by itself
            with contextlib.suppress(Exception):
                escritorio.terminate()
        if proceso.poll() is None:
            proceso.terminate()
        try:
            proceso.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proceso.kill()
            proceso.wait()
        shutil.rmtree(perfil, ignore_errors=True)


if __name__ == "__main__":
    main()
