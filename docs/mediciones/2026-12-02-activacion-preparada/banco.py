"""Comprueba Insert+Tab en un KWin aislado y un proveedor AT-SPI de prueba."""
from contextlib import ExitStack
import importlib.util
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

raiz = Path.cwd()
resultados = Path(sys.argv[1]).resolve()
resultados.mkdir(parents=True, exist_ok=True)
referencia = raiz / "docs/mediciones/2026-11-30-contrapresion-atspi/rescate-foco.py"
espec = importlib.util.spec_from_file_location("banco_rescate", referencia)
rescate = importlib.util.module_from_spec(espec)
espec.loader.exec_module(rescate)

def esperar(comprobar, mensaje, segundos=10):
    limite = time.monotonic() + segundos
    while time.monotonic() < limite:
        if comprobar():
            return
        time.sleep(0.05)
    raise RuntimeError(mensaje)

def hay_linea(archivo, texto):
    return texto in archivo.read_text(encoding="utf-8", errors="replace")

def ejecutar():
    with ExitStack() as pila:
        temporal = Path(pila.enter_context(tempfile.TemporaryDirectory(
            prefix="blindtext-sesion-monitor-teclado.", dir="/tmp")))
        runtime = temporal / "runtime"
        runtime.mkdir(mode=0o700)
        socket = runtime / "blindtext-kwin"
        protocolo = raiz / "scripts/soporte/fake-input.xml"
        cabecera = runtime / "fake-input-client-protocol.h"
        codigo = runtime / "fake-input-protocol.c"
        subprocess.run(["wayland-scanner", "client-header", protocolo, cabecera], check=True)
        subprocess.run(["wayland-scanner", "private-code", protocolo, codigo], check=True)
        inyector = runtime / "inyector"
        fuente = (raiz / "scripts/soporte/inyectar-kwin.c").read_text()
        condicion = "c != 48 && c != 58"
        assert fuente.count(condicion) == 1
        copia = runtime / "inyectar.c"
        copia.write_text(fuente.replace(condicion, "c != 48 && c != 15 && c != 58"))
        flags = subprocess.check_output(
            ["pkg-config", "--cflags", "--libs", "wayland-client"], text=True).split()
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                        "-I" + str(runtime), copia, codigo, *flags, "-o", inyector], check=True)

        entorno = {**os.environ, "XDG_RUNTIME_DIR": str(runtime), "XDG_CURRENT_DESKTOP": "KDE",
                   "GDK_BACKEND": "wayland", "WAYLAND_DISPLAY": socket.name,
                   "BLINDTEXT_KWIN_PRIVADO": "1"}
        for variable in ("DISPLAY", "WAYLAND_SOCKET", "SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"):
            entorno.pop(variable, None)
        def iniciar(nombre, argumentos, **opciones):
            ruta = resultados / ("kwin-" + nombre + ".log")
            archivo = pila.enter_context(ruta.open("wb"))
            proceso = pila.enter_context(rescate.proceso(
                argumentos, stdout=archivo, stderr=subprocess.STDOUT, **opciones))
            return proceso, ruta

        kwin, _ = iniciar("compositor", ["setpriv", "--no-new-privs", "env",
                          "KWIN_WAYLAND_NO_PERMISSION_CHECKS=1", "kwin_wayland",
                          "--virtual", "--width", "1024", "--height", "768", "--socket", socket.name],
                          env=entorno)
        esperar(lambda: socket.is_socket() and kwin.poll() is None, "KWin no creó su socket")
        socket.chmod(0o600)
        _, ventana = iniciar("ventana", [sys.executable, "-B", "scripts/sonda-gtk-teclado.py"],
                             env={**entorno, "GTK_A11Y": "none"})
        esperar(lambda: hay_linea(ventana, "sonda gtk de teclado lista"), "faltó la ventana GTK")
        entrada, teclas = iniciar("teclas", [inyector, socket], env=entorno,
                                  stdin=subprocess.PIPE, text=True)
        esperar(lambda: hay_linea(teclas, "preparado"), "el inyector no confirmó preparación")

        atspi = runtime / "atspi.sock"
        direccion = "unix:path=" + str(atspi)
        iniciar("atspi", ["dbus-daemon", "--session", "--nofork", "--address=" + direccion])
        esperar(atspi.is_socket, "faltó el bus de accesibilidad")
        entorno_lector = {**os.environ, "AT_SPI_BUS_ADDRESS": direccion, "ATSPI_DISABLE_P2P": "1",
                          "XDG_CURRENT_DESKTOP": "KDE", "BLINDTEXT_CONTEXTO_RELACIONES": "armado"}
        proveedor, evento = iniciar(
            "proveedor", [sys.executable, "-B", "scripts/banco-aplicacion-falsa.py",
                          "--escenario", "control-relacion", "--eventos", "4",
                          "--pausa-ms", "2800", "--jitter-ms", "0"], env=entorno_lector)
        esperar(lambda: hay_linea(evento, "listo:"), "el proveedor no quedó listo")
        lector, dichos = iniciar(
            "lector", [raiz / "target/debug/blindtext", "diagnostico", "hablar-foco",
                       "--eventos", "4", "--voz", "espeak"], env=entorno_lector)
        esperar(lambda: hay_linea(dichos, "listo:"), "el lector no quedó listo")
        subprocess.run([sys.executable, "scripts/enlazar-flujo-nulo.py", str(lector.pid)],
                       check=True, timeout=12)
        proveedor.send_signal(signal.SIGUSR1)
        for turno in range(1, 4):
            esperar(lambda: hay_linea(evento, f"emitido: causa={turno} "), "faltó el foco del proveedor")
            time.sleep(0.55)
            for tecla in ("110 1", "15 1", "15 0", "110 0"):
                entrada.stdin.write(tecla + "\n")
                entrada.stdin.flush()
                time.sleep(0.055)
        assert lector.wait(timeout=14) == 0, dichos.read_text()
        traza = dichos.read_text()
        frases = [linea.split('frase="', 1)[1].removesuffix('"')
                  for linea in traza.splitlines() if linea.startswith("dicho:") and 'frase="' in linea]
        avisos = [linea for linea in traza.splitlines()
                  if linea.startswith("dicho:") and "acción lista para activar" in linea]
        print("\n".join(frases), flush=True)
        assert len(avisos) == 1 and "Confirmar" in avisos[0], avisos
        causa = avisos[0].split("causa=", 1)[1].split()[0]
        assert f"nombre=voz_primer_pcm causa={causa} " in traza
        assert sum("Aplicar" in frase for frase in frases) >= 2, frases
        assert sum("Cancelar" in frase for frase in frases) >= 2, frases
        print("Insert+Tab confirmó un aviso de activación y dos controles negativos.", flush=True)

ejecutar()
