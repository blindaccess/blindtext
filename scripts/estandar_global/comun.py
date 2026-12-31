"""Alcance, detector y formato del trinquete; no compila ni descarga herramientas."""

import hashlib
import io
import json
import os
import re
import subprocess
import tarfile
from pathlib import Path
from typing import Any

PROTOCOLO = 1
LISTA = Path("docs/estandar/congelado.json")
REGLAS = {
    "lineas_archivo": 400,
    "lineas_funcion": 50,
    "metodos_publicos": 10,
    "dependencias_constructor": 7,
    "parametros": 5,
    "complejidad": 10,
    "duplicacion": 1,
    "glosario": 0,
}
EXCLUIR = ("crates/infrastructure_atspi/src/generated/",)
# Code that only tests, and the catalog of texts, have no limit of length.
PRUEBAS = re.compile(r"crates/\w+_tests/|/(tests|benches)/|/tests_\w+\.rs$|_tests\.rs$")
CATALOGO = "crates/messages/"
GLOSARIO = ("Manager", "Helper", "Service", "Controller", "Utils")
CONFIGURACION = {
    "excluir": list(EXCLUIR),
    "glosario": list(GLOSARIO),
    "duplicacion_tokens_minimos": 80,
    "version_medidas": 1,
}


class Salteada(Exception):
    """Falta un recurso necesario para ejecutar la compuerta."""


def git(raiz: Path, *argumentos: str) -> bytes:
    proceso = subprocess.run(
        ["git", "-C", str(raiz), *argumentos], capture_output=True, check=False
    )
    if proceso.returncode:
        raise ValueError(proceso.stderr.decode(errors="replace").strip())
    return proceso.stdout


def raiz_repositorio() -> Path:
    return Path(__file__).resolve().parents[2]


def seleccionar(ruta: str) -> bool:
    return (
        ruta.endswith(".rs")
        and (ruta.startswith(("crates/", "scripts/estandar_global/detector/src/")))
        and not ruta.startswith(EXCLUIR)
    )


def fuente(ruta: str, codigo: str) -> dict[str, Any]:
    return {
        "file_path": ruta,
        "codigo": codigo,
        "productivo": not (PRUEBAS.search(ruta) or ruta.startswith(CATALOGO)),
        "glosario": list(GLOSARIO),
    }


def fuentes_head(raiz: Path) -> list[Any]:
    contenido = git(raiz, "archive", "--format=tar", "HEAD")
    with tarfile.open(fileobj=io.BytesIO(contenido)) as archivo:
        return [
            fuente(item.name, archivo.extractfile(item).read().decode("utf-8"))
            for item in archivo.getmembers()
            if item.isfile() and seleccionar(item.name)
        ]


def fuentes_actuales(raiz: Path) -> list[Any]:
    rutas = git(raiz, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    resultado = []
    for ruta in sorted(set(rutas.decode().split("\0"))):
        archivo = raiz / ruta
        if seleccionar(ruta) and archivo.is_file():
            resultado.append(fuente(ruta, archivo.read_text(encoding="utf-8")))
    return resultado


def binario(raiz: Path) -> Path:
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(raiz / "target")))
    if not target.is_absolute():
        target = raiz / target
    return target / "estandar-global/debug/estandar-global-detector"


def analizar(raiz: Path, fuentes: list[dict[str, Any]]) -> dict[str, Any]:
    ejecutable = binario(raiz)
    if not ejecutable.is_file():
        raise Salteada(f"Falta {ejecutable}; compilar el detector con el comando documentado")
    proceso = subprocess.run(
        [str(ejecutable)], input=json.dumps(fuentes), text=True, capture_output=True, check=False
    )
    if proceso.returncode:
        raise ValueError(proceso.stderr.strip() or "El detector AST falló")
    resultado = json.loads(proceso.stdout)
    if resultado.get("protocolo") != PROTOCOLO:
        raise ValueError("Versión de detector incompatible; reconstruir con --locked")
    hallazgos = resultado["hallazgos"] + duplicaciones(resultado["funciones"])
    return {clave(item): item for item in hallazgos}


def duplicaciones(funciones: list[Any]) -> list[Any]:
    grupos = {}
    for funcion in funciones:
        cuerpo = funcion["cuerpo"]
        if funcion["tokens"] >= CONFIGURACION["duplicacion_tokens_minimos"]:
            huella = hashlib.sha256(cuerpo.encode()).hexdigest()
            grupos.setdefault(huella, []).append(funcion)
    resultado = []
    for huella, grupo in sorted(grupos.items()):
        if len(grupo) > 1:
            for funcion in grupo:
                resultado.append(
                    {
                        "regla": "duplicacion",
                        "archivo": funcion["archivo"],
                        "sujeto": funcion["sujeto"] + ":" + huella,
                        "medida": len(grupo),
                        "tope": 1,
                        "linea": funcion["linea"],
                    }
                )
    return resultado


def clave(item: dict[Any, Any]) -> str:
    return json.dumps([item["regla"], item["archivo"], item["sujeto"]], ensure_ascii=False)


def cargar(raiz: Path) -> dict[str, Any]:
    archivo = raiz / LISTA
    if not archivo.is_file():
        raise Salteada(f"Falta {LISTA}; congelar explícitamente la deuda de HEAD primero")
    contenido = json.loads(archivo.read_text())
    if contenido.get("protocolo") != PROTOCOLO or contenido.get("reglas") != REGLAS:
        raise ValueError(
            "La lista tiene versión o topes incompatibles; requiere decisión explícita"
        )
    if contenido.get("configuracion") != CONFIGURACION:
        raise ValueError("Cambió el alcance/glosario de la lista; requiere decisión explícita")
    entradas = contenido["entradas"]
    if len({clave(item) for item in entradas}) != len(entradas):
        raise ValueError("La lista congelada contiene identidades repetidas")
    for item in entradas:
        if item["regla"] not in REGLAS or item["medida"] <= REGLAS[item["regla"]]:
            raise ValueError("Entrada inválida en la lista congelada")
        if item.get("excepcion"):
            validar_excepcion(raiz, item)
    validar_historial(raiz, contenido)
    return contenido


def validar_excepcion(raiz: Path, item: dict[str, Any]) -> None:
    if len(str(item.get("motivo", "")).strip()) < 20:
        raise ValueError("Excepción sin motivo concreto")
    decision = item.get("decision", "")
    archivo = (raiz / decision).resolve()
    carpeta = (raiz / "docs/decisiones").resolve()
    if not decision.startswith("docs/decisiones/") or not archivo.is_relative_to(carpeta):
        raise ValueError("Excepción sin decisión dentro de docs/decisiones")
    if not archivo.is_file() or len(archivo.read_text().strip()) < 80:
        raise ValueError("La decisión de la excepción falta o no explica sus consecuencias")


def validar_reduccion(contenido: dict[str, Any], anteriores: dict[str, Any]) -> None:
    for item in contenido["entradas"]:
        anterior = anteriores.get(clave(item))
        if item.get("excepcion"):
            continue
        if anterior is None or item["medida"] > anterior["medida"]:
            raise ValueError("La lista agrega o aumenta deuda sin excepción: " + clave(item))


def validar_historial(raiz: Path, contenido: dict[str, Any]) -> None:
    ruta = str(LISTA)
    existe = git(raiz, "ls-tree", "--name-only", "HEAD", "--", ruta).strip()
    if existe:
        anterior = json.loads(git(raiz, "show", "HEAD:" + ruta))
        if contenido.get("origen_head") != anterior.get("origen_head"):
            raise ValueError("No se puede cambiar la revisión de congelamiento original")
        anteriores = {clave(item): item for item in anterior["entradas"]}
    else:
        revision = git(raiz, "rev-parse", "HEAD").decode().strip()
        if contenido.get("origen_head") != revision:
            raise ValueError("El congelamiento inicial debe corresponder a HEAD actual")
        anteriores = analizar(raiz, fuentes_head(raiz))
    validar_reduccion(contenido, anteriores)


def guardar(raiz: Path, contenido: dict[str, Any]) -> None:
    archivo = raiz / LISTA
    archivo.parent.mkdir(parents=True, exist_ok=True)
    temporal = archivo.with_suffix(".json.tmp")
    temporal.write_text(json.dumps(contenido, ensure_ascii=False, indent=2) + "\n")
    temporal.replace(archivo)


def comparar(actuales: dict[str, Any], contenido: dict[str, Any], modo: str = "todos") -> list[Any]:
    congeladas = {clave(item): item for item in contenido["entradas"]}

    def included(entry: str) -> bool:
        rule = entry["regla"]
        return modo == "todos" or (rule == "duplicacion") == (modo == "duplicacion")

    problemas = []
    for identidad, item in actuales.items():
        if not included(item):
            continue
        anterior = congeladas.get(identidad)
        if anterior is None:
            problemas.append(("nuevo", item))
        elif item["medida"] > anterior["medida"]:
            problemas.append(("crecio", item))
    for identidad, item in congeladas.items():
        if included(item) and identidad not in actuales:
            problemas.append(("obsoleto", item))
    return problemas


def imprimir(resultado: dict[str, Any], estructurado: bool) -> None:
    if estructurado:
        print(json.dumps(resultado, ensure_ascii=False))
        return
    print(f"estándar: {resultado['estado']}; {resultado['detalle']}")
    for problema in resultado.get("problemas", []):
        item = problema["hallazgo"]
        print(
            f"{problema['tipo']}: {item['archivo']}:{item.get('linea', 1)}: "
            f"{item['regla']} {item['sujeto']}; medida {item['medida']}"
        )
