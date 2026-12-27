"""Estadísticas discretas compartidas por validadores de medición."""

from __future__ import annotations
import math


def percentil_rango_cercano(datos: list[int], porcentaje: int) -> int:
    """Percentil nearest-rank: rango ceil(n*p/100), indexado desde uno."""
    if not datos or not 0 < porcentaje <= 100:
        raise ValueError("muestras o percentil inválidos")
    ordenados = sorted(datos)
    indice = math.ceil(porcentaje * len(ordenados) / 100) - 1
    return ordenados[indice]


def resumen_enteros(datos: list[int]) -> dict[str, int | float]:
    if not datos:
        raise ValueError("faltan muestras")
    return {
        "muestras": len(datos),
        "min_ns": min(datos),
        "mean_ns": sum(datos) / len(datos),
        "p50_ns": percentil_rango_cercano(datos, 50),
        "p90_ns": percentil_rango_cercano(datos, 90),
        "p95_ns": percentil_rango_cercano(datos, 95),
        "p99_ns": percentil_rango_cercano(datos, 99),
        "max_ns": max(datos),
    }
