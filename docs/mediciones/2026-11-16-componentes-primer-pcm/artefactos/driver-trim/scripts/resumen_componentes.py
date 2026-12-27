"""Compara referencia instrumentada (32 columnas) y recorte instrumentado (33)."""
import dataclasses
import json

from primer_pcm import analizar_preparacion, leer, resumir
from traza_componentes import leer as validar_recorte
from traza_componentes_base import leer as validar_referencia


def guardar_resumen(directorio, recorte):
    registros = leer(directorio / "serie.csv")
    preparacion = analizar_preparacion((directorio / "stderr.log").read_text(encoding="utf-8"))
    validar = validar_recorte if recorte else validar_referencia
    traza = validar(directorio / "traza.csv", registros)
    resultado = {
        "preparacion_ns": preparacion,
        "inicial": dataclasses.asdict(registros[0]),
        "calentamiento": [dataclasses.asdict(r) for r in registros[1:5]],
        "calientes": dataclasses.asdict(resumir(registros)),
        "frames": "sintetizadas == aceptadas == copiadas, validadas por pedido",
        "traza_validada": True, "recorte_prefijo": recorte, "componentes": traza,
    }
    (directorio / "resumen.json").write_text(
        json.dumps(resultado, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
