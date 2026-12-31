"""Estadísticas discretas compartidas por validadores de medición."""

from __future__ import annotations

import math


def percentile_range_nearest(data: list[int], percentage: int) -> int:
    """Percentil nearest-rank: rango ceil(n*p/100), indexado desde uno."""
    if not data or not 0 < percentage <= 100:
        raise ValueError("muestras o percentil inválidos")
    in_order = sorted(data)
    item_index = math.ceil(percentage * len(in_order) / 100) - 1
    return in_order[item_index]


def summary_integers(data: list[int]) -> dict[str, int | float]:
    if not data:
        raise ValueError("faltan muestras")
    return {
        "muestras": len(data),
        "min_ns": min(data),
        "mean_ns": sum(data) / len(data),
        "p50_ns": percentile_range_nearest(data, 50),
        "p90_ns": percentile_range_nearest(data, 90),
        "p95_ns": percentile_range_nearest(data, 95),
        "p99_ns": percentile_range_nearest(data, 99),
        "max_ns": max(data),
    }
