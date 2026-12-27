#!/usr/bin/env python3
"""Abre Writer privado y despacha formato sobre texto seleccionado."""
import os
import shutil
import subprocess
import tempfile
import time
import uno
from com.sun.star.beans import PropertyValue
from com.sun.star.connection import NoConnectException


def marcar(paso):
    print(f"{time.monotonic_ns()} {paso}", flush=True)


def propiedad(nombre, valor):
    resultado = PropertyValue()
    resultado.Name = nombre
    resultado.Value = valor
    return resultado


def conectar(pipe):
    contexto = uno.getComponentContext()
    resolver = contexto.ServiceManager.createInstanceWithContext(
        "com.sun.star.bridge.UnoUrlResolver", contexto)
    direccion = f"uno:pipe,name={pipe};urp;StarOffice.ComponentContext"
    limite = time.monotonic() + 30
    while True:
        try:
            return resolver.resolve(direccion)
        except NoConnectException:
            if time.monotonic() >= limite:
                raise
            time.sleep(0.2)


def main():
    runtime = os.environ["XDG_RUNTIME_DIR"]
    perfil = tempfile.mkdtemp(prefix="blindtext-writer-", dir=runtime)
    pipe = "blindtext_" + os.path.basename(perfil).replace("-", "_")
    entorno = os.environ.copy()
    entorno["SAL_USE_VCLPLUGIN"] = "gtk3"
    entorno["SAL_FORCE_ACCESSIBILITY"] = "1"
    proceso = subprocess.Popen([
        os.environ["BLINDTEXT_WRITER_BINARIO"], "--writer", "--norestore", "--nodefault",
        "--nofirststartwizard", f"-env:UserInstallation={uno.systemPathToFileUrl(perfil)}",
        f"--accept=pipe,name={pipe};urp;StarOffice.ServiceManager",
    ], env=entorno)
    documento = None
    escritorio = None
    try:
        contexto = conectar(pipe)
        gestor = contexto.ServiceManager
        escritorio = gestor.createInstanceWithContext("com.sun.star.frame.Desktop", contexto)
        documento = escritorio.loadComponentFromURL("private:factory/swriter", "_blank", 0, ())
        texto = documento.Text
        texto.String = "Texto de prueba para atributos"
        controlador = documento.CurrentController
        cursor = texto.createTextCursor()
        cursor.gotoStart(False)
        cursor.gotoEnd(True)
        controlador.select(cursor)
        marco = controlador.Frame
        marco.ContainerWindow.setFocus()
        despachador = gestor.createInstanceWithContext("com.sun.star.frame.DispatchHelper", contexto)
        marcar("ventana abierta")
        time.sleep(5)
        for nombre, orden in (("aplicar-negrita", ".uno:Bold"),
                              ("quitar-negrita", ".uno:Bold"),
                              ("aplicar-cursiva", ".uno:Italic"),
                              ("quitar-cursiva", ".uno:Italic")):
            controlador.select(cursor)
            marco.ContainerWindow.setFocus()
            despachador.executeDispatch(marco, orden, "", 0, ())
            marcar(f"{nombre} peso={cursor.CharWeight} cursiva={cursor.CharPosture}")
            time.sleep(4)
        marcar("fin writer")
        time.sleep(3)
    finally:
        if documento is not None:
            try:
                documento.dispose()
            except Exception:
                pass
        if escritorio is not None:
            try:
                escritorio.terminate()
            except Exception:
                pass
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
