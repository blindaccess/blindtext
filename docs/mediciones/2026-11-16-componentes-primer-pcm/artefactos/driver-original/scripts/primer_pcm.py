"""Validación independiente del CSV de primer PCM y percentiles por rango cercano."""

from __future__ import annotations
import csv
import io
import json
import sys
from dataclasses import asdict, dataclass
from pathlib import Path

from estadistica_muestras import percentil_rango_cercano

CABECERA = (
    "secuencia",
    "fase",
    "inicio_ns",
    "primer_pcm_ns",
    "delta_ns",
    "frecuencia_hz",
    "sintetizadas",
    "aceptadas",
    "copiadas",
)


@dataclass(frozen=True)
class Registro:
    secuencia: int
    fase: str
    inicio_ns: int
    primer_pcm_ns: int
    delta_ns: int
    frecuencia_hz: int
    sintetizadas: int
    aceptadas: int
    copiadas: int


@dataclass(frozen=True)
class Resumen:
    mediciones: int
    frecuencia_hz: int
    inicial_ns: int
    minimo_ns: int
    promedio_ns: float
    p50_ns: int
    p90_ns: int
    p95_ns: int
    p99_ns: int
    maximo_ns: int


def entero(texto):
    if (
        not isinstance(texto, str)
        or not texto.isascii()
        or not texto.isdecimal()
        or len(texto) > 20
    ):
        raise ValueError("entero CSV inválido")
    numero = int(texto)
    if numero > 2**64 - 1:
        raise ValueError("entero CSV fuera de u64")
    return numero


def analizar_preparacion(stderr: str) -> int:
    marcador = "BT_PREPARACION_NS="
    if stderr.count(marcador) != 1:
        raise ValueError("se requiere un único registro BT_PREPARACION_NS")
    lineas = [linea for linea in stderr.splitlines() if marcador in linea]
    if len(lineas) != 1 or not lineas[0].startswith(marcador):
        raise ValueError("registro BT_PREPARACION_NS mal formado")
    return entero(lineas[0][len(marcador) :])


def analizar(texto: str) -> tuple[Registro, ...]:
    if len(texto.encode()) > 65536:
        raise ValueError("CSV excesivo")
    lector = csv.DictReader(io.StringIO(texto), strict=True)
    if tuple(lector.fieldnames or ()) != CABECERA:
        raise ValueError("cabecera CSV distinta")
    registros = []
    for fila in lector:
        if set(fila) != set(CABECERA):
            raise ValueError("campos CSV distintos")
        valores = {k: entero(fila[k]) for k in CABECERA if k != "fase"}
        r = Registro(fase=fila["fase"], **valores)
        validar(r, len(registros) + 1, registros[-1] if registros else None)
        registros.append(r)
    if len(registros) != 25:
        raise ValueError("se requieren 25 pedidos completos")
    return tuple(registros)


def validar(r: Registro, esperada: int, anterior: Registro | None):
    fase = (
        "inicial" if esperada == 1 else "calentamiento" if esperada <= 5 else "medicion"
    )
    if r.secuencia != esperada or r.fase != fase:
        raise ValueError("secuencia o fase inválida")
    if (
        not 0 < r.delta_ns <= 15_000_000_000
        or r.primer_pcm_ns - r.inicio_ns != r.delta_ns
    ):
        raise ValueError("tiempo inválido o relojes incoherentes")
    if not 8000 <= r.frecuencia_hz <= 192000:
        raise ValueError("frecuencia inválida")
    if not 0 < r.sintetizadas == r.aceptadas == r.copiadas:
        raise ValueError("PCM incompleto")
    if anterior and (
        r.inicio_ns <= anterior.primer_pcm_ns
        or r.frecuencia_hz != anterior.frecuencia_hz
    ):
        raise ValueError("pedidos superpuestos o frecuencia cambiante")


def resumir(registros: tuple[Registro, ...]) -> Resumen:
    datos = sorted(r.delta_ns for r in registros if r.fase == "medicion")
    if len(datos) != 20:
        raise ValueError("faltan mediciones")

    return Resumen(
        len(datos),
        registros[0].frecuencia_hz,
        registros[0].delta_ns,
        datos[0],
        sum(datos) / len(datos),
        *(percentil_rango_cercano(datos, p) for p in (50, 90, 95, 99)),
        datos[-1],
    )


def leer(ruta: Path) -> tuple[Registro, ...]:
    with ruta.open("rb") as archivo:
        datos = archivo.read(65537)
    if len(datos) > 65536:
        raise ValueError("archivo CSV excesivo")
    return analizar(datos.decode("utf-8"))


def main():
    if len(sys.argv) != 3:
        raise SystemExit("uso: primer_pcm.py serie-1.csv serie-2.csv")
    series = [leer(Path(p)) for p in sys.argv[1:]]
    if series[0][0].frecuencia_hz != series[1][0].frecuencia_hz:
        raise ValueError("frecuencias entre series distintas")
    resultado = {
        "unidad": "ns",
        "fin": "observación en callback antes de queue_buffer",
        "percentiles": "rango más cercano, sin interpolación",
        "series": [asdict(resumir(r)) for r in series],
    }
    print(json.dumps(resultado, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
