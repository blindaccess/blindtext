#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

codigo=$(cd "$1" && pwd)
salida=$(cd "$2" && pwd)
perfil=$3
laboratorio="$salida/guiones"
mkdir "$laboratorio"
for archivo in "$codigo"/scripts/*; do
    nombre=${archivo##*/}
    case "$nombre" in
        prueba-aplicacion-gtk.py|conducir-texto.py) ;;
        *) ln -s "$archivo" "$laboratorio/$nombre" ;;
    esac
done
export BLINDTEXT_REGISTRAR_DICHOS="$salida/revision.dichos"
export BLINDTEXT_GUIONES="$codigo/scripts"
export BLINDTEXT_PANTALLA="$salida/revision.pantalla"
export BLINDTEXT_REVISION_CHROMIUM=${4:-}

cat >"$laboratorio/prueba-aplicacion-gtk.py" <<'PY'
import os
import time
from pathlib import Path

fixture = os.environ["BLINDTEXT_REVISION_CHROMIUM"]
if fixture:
    perfil = Path(os.environ["XDG_RUNTIME_DIR"]) / "perfil-chromium"
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as pasos:
        pasos.write(f"{time.monotonic_ns()} texto-ventana\n")
    os.execvp("chromium", [
        "chromium", "--ozone-platform=wayland", "--force-renderer-accessibility",
        "--disable-gpu", "--kiosk", "--no-first-run", "--no-default-browser-check",
        f"--user-data-dir={perfil}", Path(fixture).as_uri(),
    ])

import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk

pasos = Path(os.environ["PASO_ARCHIVO"])
pantalla = Path(os.environ["BLINDTEXT_PANTALLA"])

def escribir(archivo, registro):
    with archivo.open("a", encoding="utf-8") as salida:
        print(registro, file=salida)

def abrir(aplicacion):
    ventana = Gtk.ApplicationWindow(application=aplicacion, title="Prueba de revisión")
    ventana.set_default_size(480, 220)
    caja = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    marco = Gtk.ScrolledWindow(vexpand=True)
    vista = Gtk.TextView(accepts_tab=False, left_margin=24)
    buffer = vista.get_buffer()
    renglones = [f"Renglón {n:02d} faro" for n in range(1, 71)]
    renglones[1] = ""
    buffer.set_text("\n".join(renglones))
    buffer.place_cursor(buffer.get_start_iter())
    marco.set_child(vista)
    protegido = Gtk.PasswordEntry()
    protegido.set_text("clave privada de ensayo")
    caja.append(marco)
    caja.append(protegido)
    ventana.set_child(caja)

    def desplazar(fila):
        existe, iterador = buffer.get_iter_at_line(fila - 1)
        assert existe
        ajuste = marco.get_vadjustment()
        ajuste.set_value(vista.get_iter_location(iterador).y)
        visible, _y = vista.get_line_at_y(vista.get_visible_rect().y)
        escribir(pantalla, f"vista {visible.get_line() + 1} cursor {buffer.props.cursor_position}")

    def teclas(_controlador, tecla, _codigo, _estado):
        if tecla in (Gdk.KEY_F6, Gdk.KEY_F7):
            vista.grab_focus()
            GLib.timeout_add(200, lambda: (desplazar(36 if tecla == Gdk.KEY_F6 else 2), False)[1])
            return True
        if tecla in (Gdk.KEY_r, Gdk.KEY_End):
            escribir(pantalla, "atajo entregado a la aplicación")
        return False

    def registrar_foco(_controlador, nombre):
        escribir(pantalla, f"foco {nombre} cursor {buffer.props.cursor_position}")

    controlador = Gtk.EventControllerKey()
    controlador.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    controlador.connect("key-pressed", teclas)
    ventana.add_controller(controlador)
    for widget, nombre in ((vista, "texto"), (protegido, "protegido")):
        foco = Gtk.EventControllerFocus()
        foco.connect("enter", registrar_foco, nombre)
        widget.add_controller(foco)
    ventana.present()
    vista.grab_focus()
    escribir(pasos, f"{time.monotonic_ns()} texto-ventana")

app = Gtk.Application(application_id="ar.blindtext.PruebaRevisionLector")
app.connect("activate", abrir)
app.run(None)
PY

cat >"$laboratorio/conducir-texto.py" <<'PY'
import argparse
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_GUIONES"])
import importlib

teclado = importlib.import_module("conducir-texto")
argumentos = argparse.ArgumentParser()
argumentos.add_argument("fifo")
argumentos.add_argument("pasos")
argumentos.add_argument("--tecla-lector")
datos, _ = argumentos.parse_known_args()
teclado.LECTOR = teclado.INSERT if datos.tecla_lector == "insert" else teclado.BLOQUEO_MAYUSCULAS

pasos_gtk = (
    ("desplazar", 0xFFC3, False),
    ("activar", 0x72, True),
    ("cambiar-foco", 0xFF09, False),
    ("leer-con-otro-foco", 0xFF57, True),
    ("desactivar", 0x72, True),
    ("rechazar-protegido", 0x72, True),
    ("volver-al-texto", 0xFFC4, False),
    ("activar-con-borde-vacio", 0x72, True),
    ("leer-borde-vacio", 0xFF57, True),
)
pasos_chromium = (
    ("descartar-avisos", 0xFF1B, False),
    ("desplazar", 0xFFC5, False),
    ("activar", 0x72, True),
    ("leer-renglon", 0xFF57, True),
    ("desactivar", 0x72, True),
)
pasos = pasos_chromium if os.environ["BLINDTEXT_REVISION_CHROMIUM"] else pasos_gtk
for paso, orden, con_lector in pasos:
    teclado.anotar(datos.pasos, paso)
    if con_lector:
        teclado.con_lector(datos.fifo, orden)
    else:
        teclado.enviar(datos.fifo, f"tecla {orden:X}")
    teclado.esperar(2600)
teclado.anotar(datos.pasos, "fin")
PY

timeout -k 10s 135s "$laboratorio/medir-texto.sh" --modo pasos --tecla-lector "$perfil" \
    --binario "${READER:-$codigo/target/debug/blindtext}" --salida "$salida/revision" >"$salida/ejecucion.log" 2>&1

python3 - "$salida" <<'PY'
import os
import re
import sys
from pathlib import Path

salida = Path(sys.argv[1])
assert (salida / "revision.estado").read_text().strip() == "0"
dichos = (salida / "revision.dichos").read_text()
frases = [linea.split("\t", 1)[1] for linea in dichos.splitlines() if "\t" in linea]
if os.environ["BLINDTEXT_REVISION_CHROMIUM"]:
    renglon = "cero segmento cero cero גדהוזחטיכלמנסעפצקרשת"
    for frase in ("Revisión plana activada. " + renglon, renglon, "Revisión plana desactivada."):
        assert frase in frases, frases
    intervalos = (("activar", "leer-renglon"), ("leer-renglon", "desactivar"), ("desactivar", "fin"))
else:
    pantalla = (salida / "revision.pantalla").read_text().splitlines()
    assert "vista 36 cursor 0" in pantalla, pantalla
    assert "vista 2 cursor 0" in pantalla, pantalla
    assert "foco protegido cursor 0" in pantalla, pantalla
    assert "atajo entregado a la aplicación" not in pantalla, pantalla
    assert "clave privada de ensayo" not in dichos, dichos
    assert [frase for frase in frases if frase.startswith(
        ("Revisión plana", "No hay texto visible", "Renglón"))] == [
        "Revisión plana activada. Renglón treinta y seis faro",
        "Renglón treinta y seis faro",
        "Revisión plana desactivada.",
        "No hay texto visible para revisar.",
        "Revisión plana activada. Vista parcial. Renglón cero tres faro",
        "Renglón cero tres faro",
    ], frases
    intervalos = (
        ("activar", "cambiar-foco"),
        ("leer-con-otro-foco", "desactivar"),
        ("desactivar", "rechazar-protegido"),
        ("rechazar-protegido", "volver-al-texto"),
        ("activar-con-borde-vacio", "leer-borde-vacio"),
        ("leer-borde-vacio", "fin"),
    )


def pasos():
    for linea in (salida / "revision.pasos").read_text().splitlines():
        instante, nombre = linea.split(" ", 1)
        yield nombre, int(instante)

instantes = dict(pasos())
tramos = [int(inicio) for inicio in re.findall(
    r"^tramo ns_inicio=(\d+)", (salida / "revision.tramos").read_text(), re.M)]
for nombre, siguiente in intervalos:
    assert any(instantes[nombre] <= t < instantes[siguiente] for t in tramos), nombre
    print(f"{nombre}: audio registrado")
PY
