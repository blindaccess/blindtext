#!/usr/bin/env python3
"""Orquesta ocho corridas pareadas de la medición de normalización."""

import csv
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import tomllib
from datetime import datetime, timezone
from pathlib import Path


TOOLCHAIN = "1.100.0"
ETIQUETAS = ("base", "candidato")
ORDEN = (
    ("base", 1),
    ("candidato", 1),
    ("candidato", 2),
    ("base", 2),
    ("candidato", 3),
    ("base", 3),
    ("base", 4),
    ("candidato", 4),
)
CAMPOS = [
    "tipo", "ronda", "posicion", "caso", "nombre", "entrada", "opciones",
    "ns", "bytes", "fnv1a64",
]
RETIRAR = {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTUP_TOOLCHAIN", "PYTHONOPTIMIZE"}


def comprobar(condicion, mensaje):
    if not condicion:
        raise RuntimeError(mensaje)


def sha256(ruta):
    return hashlib.sha256(ruta.read_bytes()).hexdigest()


def ejecutar(comando, entorno, cwd=None, timeout=300, registro=None):
    opciones = {"capture_output": True}
    if registro is not None:
        opciones = {"stdout": registro, "stderr": subprocess.STDOUT}
    return subprocess.run(
        comando,
        cwd=cwd,
        env=entorno,
        text=True,
        **opciones,
        check=True,
        timeout=timeout,
    )


def preparar_entorno():
    entorno = os.environ.copy()
    retiradas = []
    for nombre in list(entorno):
        if nombre in RETIRAR or nombre.startswith("CARGO_PROFILE_MEDICION_"):
            retiradas.append(nombre)
            entorno.pop(nombre)
    entorno["PATH"] = str(Path.home() / ".cargo/bin") + ":" + entorno["PATH"]
    entorno["CARGO_BUILD_JOBS"] = "2"
    entorno["CARGO_INCREMENTAL"] = "0"
    entorno["LC_ALL"] = "C.UTF-8"
    entorno["RUSTUP_TOOLCHAIN"] = TOOLCHAIN
    return entorno, sorted(retiradas)


def verificar_fuente(raiz, etiqueta):
    fuente = raiz / etiqueta
    ejemplo = fuente / "crates/pruebas_extremo_a_extremo/examples/costo_normalizacion.rs"
    analizador = fuente / "docs/revisiones/2026-11-05-costo-normalizacion/nativo/analisis.py"
    manifiesto = fuente / "Cargo.toml"
    for ruta in (ejemplo, analizador, manifiesto):
        comprobar(ruta.is_file(), f"falta fuente requerida: {ruta}")
    return fuente, ejemplo, analizador


def compilar(raiz, etiqueta, target_raiz, entorno):
    fuente, ejemplo, analizador = verificar_fuente(raiz, etiqueta)
    target = target_raiz / etiqueta
    comprobar(not target.exists(), f"el target debe ser nuevo e inexistente: {target}")
    entorno_compilacion = entorno.copy()
    entorno_compilacion["CARGO_TARGET_DIR"] = str(target)
    comando = [
        "cargo", "build", "--locked", "--offline", "--profile", "medicion",
        "-p", "pruebas_extremo_a_extremo", "--example", "costo_normalizacion",
    ]
    log = raiz / "resultados" / f"compilar-{etiqueta}.log"
    inicio = datetime.now(timezone.utc).isoformat()
    tomado = time.monotonic_ns()
    with log.open("w", encoding="utf-8") as registro:
        ejecutar(comando, entorno_compilacion, cwd=fuente, timeout=1800,
                 registro=registro).check_returncode()
    duracion = time.monotonic_ns() - tomado
    binario = target / "medicion/examples/costo_normalizacion"
    comprobar(binario.is_file(), f"no apareció el binario: {binario}")
    copia = raiz / "resultados" / f"bin-{etiqueta}"
    shutil.copy2(binario, copia)
    perfil_fuente = tomllib.loads((fuente / "Cargo.toml").read_text())
    metadatos = {
        "ejemplo_sha256": sha256(ejemplo),
        "analizador_sha256": sha256(analizador),
        "manifiesto_sha256": sha256(fuente / "Cargo.toml"),
        "perfil": perfil_fuente.get("profile", {}).get("medicion"),
        "build": {
            "comando": comando,
            "inicio_utc": inicio,
            "duracion_externa_ns": duracion,
            "log": log.name,
            "log_sha256": sha256(log),
            "binario": copia.name,
            "binario_sha256": sha256(copia),
        },
    }
    return metadatos


def medir(raiz, etiqueta, numero, posicion, entorno, binarios):
    csv_ruta = raiz / "resultados" / f"{etiqueta}-{numero}.csv"
    comando = [str(binarios[etiqueta]), str(csv_ruta)]
    inicio = datetime.now(timezone.utc).isoformat()
    tomado = time.monotonic_ns()
    proceso = ejecutar(comando, entorno, timeout=300)
    return {
        "posicion": posicion,
        "tag": etiqueta,
        "proceso": numero,
        "csv": csv_ruta.name,
        "csv_sha256": sha256(csv_ruta),
        "comando": comando,
        "inicio_utc": inicio,
        "duracion_externa_ns": time.monotonic_ns() - tomado,
        "stdout_sha256": hashlib.sha256(proceso.stdout.encode()).hexdigest(),
        "stderr_sha256": hashlib.sha256(proceso.stderr.encode()).hexdigest(),
        "stdout": proceso.stdout,
        "stderr": proceso.stderr,
    }


def leer_declaraciones(ruta):
    with ruta.open(newline="", encoding="utf-8") as archivo:
        lector = csv.DictReader(archivo)
        comprobar(lector.fieldnames == CAMPOS, f"cabecera CSV inesperada: {ruta}")
        filas = list(lector)
    comprobar(len(filas) == 4007, f"cantidad de filas inesperada en {ruta}: {len(filas)}")
    return [fila for fila in filas if fila["tipo"] in {"configuracion", "resultado"}]


def comprobar_salidas(raiz):
    referencia = None
    for etiqueta, numero in ORDEN:
        actuales = leer_declaraciones(raiz / "resultados" / f"{etiqueta}-{numero}.csv")
        if referencia is None:
            referencia = actuales
        comprobar(actuales == referencia, f"entradas/opciones/salidas distintas: {etiqueta}-{numero}")


def analizar_parejas(raiz, entorno, analizador):
    for etiqueta in ETIQUETAS:
        for bloque, pareja in enumerate(((1, 2), (3, 4)), start=1):
            rutas = [raiz / "resultados" / f"{etiqueta}-{numero}.csv" for numero in pareja]
            comando = [sys.executable, "-B", str(analizador), *(str(ruta) for ruta in rutas)]
            proceso = ejecutar(comando, entorno, timeout=120)
            datos = json.loads(proceso.stdout)
            salida = raiz / "resultados" / f"analisis-{etiqueta}-bloque{bloque}.json"
            salida.write_text(json.dumps(datos, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def datos_entorno(entorno):
    compilador = ejecutar(["rustc", "-Vv"], entorno, timeout=30).stdout
    comprobar(f"release: {TOOLCHAIN}" in compilador, "rustc no coincide con el toolchain solicitado")
    sistema = ejecutar(["uname", "-a"], entorno, timeout=30).stdout
    cpu = ejecutar(["lscpu", "-J"], entorno, timeout=30).stdout
    carga = Path("/proc/loadavg").read_text(encoding="ascii").strip()
    return compilador, sistema, cpu, carga


def compilar_variantes(raiz, target_raiz, entorno, metadatos):
    binarios = {}
    for etiqueta in ETIQUETAS:
        metadatos.setdefault("variantes", {})[etiqueta] = compilar(
            raiz, etiqueta, target_raiz, entorno
        )
        binarios[etiqueta] = raiz / "resultados" / f"bin-{etiqueta}"
    analizador_base = verificar_fuente(raiz, "base")[2]
    analizador_candidato = verificar_fuente(raiz, "candidato")[2]
    comprobar(sha256(analizador_base) == sha256(analizador_candidato), "analizadores distintos")
    metadatos["analizador_sha256"] = sha256(analizador_base)
    return binarios, analizador_base


def main():
    reloj_inicio = time.monotonic_ns()
    comprobar(sys.version_info >= (3, 11), "se requiere Python 3.11 o posterior")
    comprobar(not sys.flags.optimize, "no ejecutar Python con -O")
    comprobar(len(sys.argv) == 3, "uso: runner.py raiz_de_ensayo target_externo")
    raiz = Path(sys.argv[1]).resolve()
    target_raiz = Path(sys.argv[2]).resolve()
    comprobar(raiz.is_dir(), f"no existe la raíz del ensayo: {raiz}")
    comprobar(target_raiz.is_absolute(), "el target externo debe ser absoluto")
    resultados = raiz / "resultados"
    resultados.mkdir()
    fuentes = json.loads((raiz / "fuentes.json").read_text(encoding="utf-8"))
    comprobar(set(fuentes) == set(ETIQUETAS), "fuentes.json debe contener base y candidato")
    entorno, retiradas = preparar_entorno()
    compilador, sistema, cpu, carga_inicio = datos_entorno(entorno)
    metadatos = {
        "fuentes": fuentes,
        "fuentes_json_sha256": sha256(raiz / "fuentes.json"),
        "toolchain_solicitado": TOOLCHAIN,
        "compilador": compilador,
        "sistema": sistema,
        "cpu": cpu,
        "carga_inicial": carga_inicio,
        "entorno_retirado_solo_nombres": retiradas,
        "fecha_inicio_utc": datetime.now(timezone.utc).isoformat(),
        "nice": os.nice(0),
        "jobs": 2,
        "incremental": 0,
        "perfil": "medicion",
    }
    binarios, analizador_base = compilar_variantes(raiz, target_raiz, entorno, metadatos)
    metadatos["procesos"] = [
        medir(raiz, etiqueta, numero, posicion, entorno, binarios)
        for posicion, (etiqueta, numero) in enumerate(ORDEN, start=1)
    ]
    comprobar_salidas(raiz)
    analizar_parejas(raiz, entorno, analizador_base)
    _, _, _, carga_fin = datos_entorno(entorno)
    metadatos["carga_final"] = carga_fin
    metadatos["fecha_fin_utc"] = datetime.now(timezone.utc).isoformat()
    metadatos["duracion_total_externa_ns"] = time.monotonic_ns() - reloj_inicio
    metadatos["configuracion_y_salidas_identicas_entre_ocho_csv"] = True
    metadatos["nota"] = "Ocho procesos exploratorios; no establecen significancia estadística."
    (resultados / "procedencia.json").write_text(
        json.dumps(metadatos, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps({"resultado": "completo", "procesos": len(ORDEN), "directorio": str(resultados)}))


if __name__ == "__main__":
    main()
