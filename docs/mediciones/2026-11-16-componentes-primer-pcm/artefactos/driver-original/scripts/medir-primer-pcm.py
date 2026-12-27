#!/usr/bin/python3
"""Enlaza un único stream propio en el grafo privado y conserva dos series completas."""
from __future__ import annotations
import dataclasses
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import time
from dataclasses import dataclass

from primer_pcm import analizar_preparacion, leer, resumir
from traza_componentes import leer as validar_traza


@dataclass(frozen=True)
class Seleccion:
    fuente: int
    sumidero: int
    salida: int | None
    entradas: tuple[int, ...]
    enlaces: tuple[tuple[int, int, str], ...]


def comando(args):
    r = subprocess.run(args, capture_output=True, timeout=3)
    if r.returncode or len(r.stdout) > 4 * 1024 * 1024:
        raise RuntimeError(
            "falló herramienta " + args[0] + ": " + r.stderr.decode(errors="replace")
        )
    return r.stdout


def props(o):
    return o.get("info", {}).get("props", {})


def numero(v):
    if isinstance(v, bool):
        return None
    try:
        n = int(v)
        return n if 0 <= n <= 2**32 - 1 else None
    except (TypeError, ValueError):
        return None


def seleccionar(pid):
    lista = json.loads(comando(["pw-dump"]))
    if not isinstance(lista, list) or not all(isinstance(o, dict) for o in lista):
        raise RuntimeError("grafo ilegible")
    clientes = {
        o["id"]: numero(props(o).get("pipewire.sec.pid", props(o).get("application.process.id")))
        for o in lista
        if o.get("type") == "PipeWire:Interface:Client"
    }
    nodos = [o for o in lista if o.get("type") == "PipeWire:Interface:Node"]
    fuentes = [o["id"] for o in nodos if clientes.get(numero(props(o).get("client.id"))) == pid]
    sumideros = [
        o["id"]
        for o in nodos
        if props(o).get("node.name") == "blindtext.audio.nulo"
        and props(o).get("media.class") == "Audio/Sink"
    ]
    if len(fuentes) > 1 or len(sumideros) > 1:
        raise RuntimeError("nodos ambiguos")
    if not fuentes or not sumideros:
        return None
    puertos = [o for o in lista if o.get("type") == "PipeWire:Interface:Port"]
    salidas = [
        o["id"]
        for o in puertos
        if numero(props(o).get("node.id")) == fuentes[0]
        and o.get("info", {}).get("direction") == "output"
        and props(o).get("audio.channel") == "MONO"
    ]
    entradas = tuple(
        o["id"]
        for o in puertos
        if numero(props(o).get("node.id")) == sumideros[0]
        and o.get("info", {}).get("direction") == "input"
        and props(o).get("audio.channel") in ("FL", "FR")
    )
    enlaces = tuple(
        (
            numero(o["info"].get("output-port-id")),
            numero(o["info"].get("input-port-id")),
            o["info"].get("state"),
        )
        for o in lista
        if o.get("type") == "PipeWire:Interface:Link" and "info" in o
    )
    if len(salidas) > 1 or len(entradas) > 2:
        raise RuntimeError("puertos ambiguos")
    return Seleccion(fuentes[0], sumideros[0], salidas[0] if salidas else None, entradas, enlaces)


def configurar(seleccion, configurados):
    for nodo, direccion, canales in [
        (seleccion.fuente, "Output", "channels = 1 position = [ MONO ]"),
        (seleccion.sumidero, "Input", "channels = 2 position = [ FL FR ]"),
    ]:
        if nodo in configurados:
            continue
        comando(
            [
                "pw-cli",
                "set-param",
                str(nodo),
                "PortConfig",
                "{ direction = "
                + direccion
                + " mode = dsp format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 "
                + canales
                + " } }",
            ]
        )
        configurados.add(nodo)


def enlazar(hijo):
    limite = time.monotonic() + 10
    configurados = set()
    while time.monotonic() < limite:
        if hijo.poll() is not None:
            raise RuntimeError("sonda terminó antes de enlazar")
        s = seleccionar(hijo.pid)
        if s is not None:
            if s.salida is None or len(s.entradas) != 2:
                configurar(s, configurados)
            else:
                estados = {(a, b): e for a, b, e in s.enlaces}
                deseados = [(s.salida, b) for b in s.entradas]
                if any(estados.get(par) == "error" for par in deseados):
                    raise RuntimeError("enlace rechazado")
                if all(estados.get(par) == "active" for par in deseados):
                    return s
                faltantes = [par for par in deseados if par not in estados]
                if faltantes:
                    comando(["pw-link", *(str(x) for x in faltantes[0])])
        time.sleep(0.02)
    raise RuntimeError("no se activó el enlace en diez segundos")


def serie(binario, destino, indice):
    csv = destino / f"serie-{indice}.csv"
    with csv.open("xb") as salida, (destino / f"serie-{indice}.log").open("xb") as errores:
        hijo = subprocess.Popen(
            [str(binario)], stdin=subprocess.PIPE, stdout=salida, stderr=errores
        )
        try:
            seleccion = enlazar(hijo)
            hijo.stdin.write(b"enlazado\n")
            hijo.stdin.flush()
            hijo.stdin.close()
            if hijo.wait(timeout=150) != 0:
                raise RuntimeError("sonda falló; descartar CSV parcial")
            duracion_ns = analizar_preparacion(
                (destino / f"serie-{indice}.log").read_text(encoding="utf-8")
            )
            (destino / f"preparacion-{indice}.json").write_text(
                json.dumps(
                    {
                        "duracion_ns": duracion_ns,
                        "ambito": "PreparacionEspeak::nueva()",
                    },
                    ensure_ascii=False,
                    indent=2,
                )
                + "\n",
                encoding="utf-8",
            )
            (destino / f"grafo-{indice}.json").write_text(
                json.dumps(dataclasses.asdict(seleccion), indent=2) + "\n"
            )
        finally:
            if hijo.poll() is None:
                hijo.terminate()
                try:
                    hijo.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    hijo.kill()
                    hijo.wait()


def guardar_json(ruta, datos):
    ruta.write_text(json.dumps(datos, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def verificar_runtime():
    """Comprueba el servidor privado antes de configurar exclusivamente sus nodos."""
    runtime = Path(os.environ["XDG_RUNTIME_DIR"]).resolve(strict=True)
    if runtime.name != "runtime" or not runtime.parent.name.startswith("blindtext-sesion-audio."):
        raise RuntimeError("requiere audio-nulo.sh privado")
    if os.environ.get("PIPEWIRE_REMOTE") or os.environ.get("PIPEWIRE_RUNTIME_DIR"):
        raise RuntimeError("no se acepta redirección de PipeWire")
    pid = numero(os.environ.get("BLINDTEXT_PIPEWIRE_PID"))
    if not pid:
        raise RuntimeError("falta el PID del PipeWire privado")
    proc = Path("/proc") / str(pid)
    entorno = dict(
        item.split(b"=", 1)
        for item in (proc / "environ").read_bytes().split(b"\0")
        if b"=" in item
    )
    ejecutable = (proc / "cmdline").read_bytes().split(b"\0", 1)[0]
    if Path(os.fsdecode(ejecutable)).name != "pipewire":
        raise RuntimeError("el PID informado no ejecuta pipewire")
    if entorno.get(b"XDG_RUNTIME_DIR") != os.fsencode(runtime):
        raise RuntimeError("el servidor no pertenece al runtime privado")
    if proc.stat().st_uid != os.getuid():
        raise RuntimeError("el servidor privado tiene otro dueño")
    return runtime, pid


def grafo_propio(pid, seleccion=None):
    """Conserva parámetros y formatos de stream/sink, sus puertos y enlaces."""
    inicio = time.monotonic_ns()
    lista = json.loads(comando(["pw-dump"]))
    if not isinstance(lista, list) or not all(isinstance(o, dict) for o in lista):
        raise RuntimeError("grafo ilegible")
    clientes = {
        o["id"] for o in lista
        if o.get("type") == "PipeWire:Interface:Client"
        and numero(props(o).get("pipewire.sec.pid", props(o).get("application.process.id"))) == pid
    }
    nodos = {
        o["id"] for o in lista
        if o.get("type") == "PipeWire:Interface:Node"
        and (
            numero(props(o).get("client.id")) in clientes
            or props(o).get("node.name") == "blindtext.audio.nulo"
        )
    }
    if seleccion is not None:
        nodos.update((seleccion.fuente, seleccion.sumidero))
    puertos = {
        o["id"] for o in lista
        if o.get("type") == "PipeWire:Interface:Port"
        and numero(props(o).get("node.id")) in nodos
    }
    objetos = [
        o for o in lista
        if o.get("id") in clientes | nodos | puertos
        or (
            o.get("type") == "PipeWire:Interface:Link"
            and (
                numero(o.get("info", {}).get("output-node-id")) in nodos
                or numero(o.get("info", {}).get("input-node-id")) in nodos
            )
        )
        or o.get("type") == "PipeWire:Interface:Core"
        or (
            o.get("type") == "PipeWire:Interface:Metadata"
            and props(o).get("metadata.name") == "settings"
        )
    ]
    return {
        "inicio_monotonic_ns": inicio,
        "fin_monotonic_ns": time.monotonic_ns(),
        "pid_hijo": pid,
        "seleccion": dataclasses.asdict(seleccion) if seleccion else None,
        "objetos": objetos,
    }


def capturar_grafo(ruta, pid, seleccion=None):
    # An inspection failure is also persisted; it never overwrites the CSV or stderr.
    try:
        datos = grafo_propio(pid, seleccion)
    except (OSError, ValueError, csv.Error, RuntimeError, subprocess.SubprocessError) as error:
        datos = {"error": str(error), "pid_hijo": pid, "monotonic_ns": time.monotonic_ns()}
    guardar_json(ruta, datos)
    return datos


def detener(hijo):
    if hijo.poll() is None:
        hijo.terminate()
        try:
            hijo.wait(timeout=3)
        except subprocess.TimeoutExpired:
            hijo.kill()
            hijo.wait(timeout=3)


def medir_hijo(hijo, directorio, estado):
    capturar_grafo(directorio / "grafo-antes.json", hijo.pid)
    seleccion = enlazar(hijo)
    estado["seleccion"] = dataclasses.asdict(seleccion)
    enlazado = capturar_grafo(directorio / "grafo-enlazado.json", hijo.pid, seleccion)
    if "error" in enlazado:
        raise RuntimeError("no se pudo conservar el grafo enlazado")
    estado["enlazado_monotonic_ns"] = time.monotonic_ns()
    hijo.stdin.write(b"enlazado\n")
    hijo.stdin.flush()
    hijo.stdin.close()
    estado["codigo_salida"] = hijo.wait(timeout=150)
    estado["fin_hijo_monotonic_ns"] = time.monotonic_ns()
    estado["duracion_enlace_observada_ns"] = estado["fin_hijo_monotonic_ns"] - estado["enlazado_monotonic_ns"]
    if estado["codigo_salida"] != 0:
        raise RuntimeError("sonda falló; CSV conservado como parcial")


def resumir_componentes(directorio, instrumentado):
    registros = leer(directorio / "serie.csv")
    preparacion = analizar_preparacion((directorio / "stderr.log").read_text(encoding="utf-8"))
    traza = validar_traza(directorio / "traza.csv", registros) if instrumentado else None
    guardar_json(directorio / "resumen.json", {
        "preparacion_ns": preparacion,
        "inicial": dataclasses.asdict(registros[0]),
        "calentamiento": [dataclasses.asdict(r) for r in registros[1:5]],
        "calientes": dataclasses.asdict(resumir(registros)),
        "frames": "sintetizadas == aceptadas == copiadas, validadas por pedido",
        "traza_validada": bool(traza), "componentes": traza,
    })


def proceso_componentes(binario, destino, nombre, instrumentado, contexto):
    runtime, pid_servidor = contexto
    directorio = destino / nombre
    directorio.mkdir()
    estado = {
        "nombre": nombre,
        "binario": str(binario),
        "instrumentado": instrumentado,
        "runtime": str(runtime),
        "pid_pipewire": pid_servidor,
        "quantum_solicitado": os.environ.get("BLINDTEXT_AUDIO_QUANTUM"),
        "inicio_monotonic_ns": time.monotonic_ns(),
        "completo": False,
        "error": None,
    }
    guardar_json(directorio / "estado.json", estado)
    entorno = os.environ.copy()
    entorno.pop("BLINDTEXT_TRAZA_DESTINO", None)
    if instrumentado:
        entorno["BLINDTEXT_TRAZA_DESTINO"] = str(directorio / "traza.csv")
    hijo = None
    try:
        with (directorio / "serie.csv").open("xb") as salida, (directorio / "stderr.log").open("xb") as errores:
            # argv[0] only: preparation still waits for the confirmation on stdin.
            hijo = subprocess.Popen([str(binario)], stdin=subprocess.PIPE, stdout=salida,
                                    stderr=errores, cwd=directorio, env=entorno)
            estado["pid_hijo"] = hijo.pid
            medir_hijo(hijo, directorio, estado)
        resumir_componentes(directorio, instrumentado)
        estado["completo"] = True
    except (OSError, ValueError, csv.Error, RuntimeError, subprocess.SubprocessError) as error:
        estado["error"] = str(error)
    finally:
        if hijo is not None:
            detener(hijo)
            estado["codigo_salida"] = hijo.returncode
            seleccion = Seleccion(**estado["seleccion"]) if "seleccion" in estado else None
            capturar_grafo(directorio / "grafo-despues.json", hijo.pid, seleccion)
        estado["fin_monotonic_ns"] = time.monotonic_ns()
        estado["duracion_proceso_ns"] = estado["fin_monotonic_ns"] - estado["inicio_monotonic_ns"]
        guardar_json(directorio / "estado.json", estado)
    return estado


def componentes(base, instrumentado, destino):
    runtime, pid_servidor = verificar_runtime()
    destino = destino.resolve()
    destino.mkdir()
    servidor = runtime.parent / "config" / "pipewire" / "pipewire.conf.d" / "99-blindtext-quantum.conf"
    if servidor.is_file():
        (destino / "configuracion-servidor.conf").write_bytes(servidor.read_bytes())
    resultados = []
    for nombre, binario, traza in (
        ("base-1", base, False), ("instrumentado-1", instrumentado, True),
        ("instrumentado-2", instrumentado, True), ("base-2", base, False),
    ):
        resultados.append(proceso_componentes(binario, destino, nombre, traza, (runtime, pid_servidor)))
        guardar_json(destino / "matriz.json", resultados)
    return 0 if all(r["completo"] for r in resultados) else 1


def main():
    if sys.argv[1:2] == ["--componentes"]:
        if len(sys.argv) != 5:
            raise SystemExit("uso: medir-primer-pcm.py --componentes BIN_BASE BIN_TRAZA DESTINO_NUEVO")
        return componentes(Path(sys.argv[2]).resolve(strict=True),
                           Path(sys.argv[3]).resolve(strict=True), Path(sys.argv[4]))
    runtime = Path(os.environ["XDG_RUNTIME_DIR"]).resolve()
    if runtime.name != "runtime" or not runtime.parent.name.startswith("blindtext-sesion-audio."):
        raise RuntimeError("requiere audio-nulo.sh privado")
    binario = Path(sys.argv[1]).resolve(strict=True)
    destino = Path(sys.argv[2])
    destino.mkdir()
    for indice in (1, 2):
        serie(binario, destino, indice)
    print("dos series completas de primer PCM, con enlaces activos y cierre de cada stream")


if __name__ == "__main__":
    raise SystemExit(main())
