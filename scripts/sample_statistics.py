"""Discrete statistics that the checks of the measurements share."""

from __future__ import annotations

import math
from typing import TypeVar

Number = TypeVar("Number", int, float)


def percentile_range_nearest(data: list[Number], percentage: int) -> Number:
    """Nearest-rank percentile: rank ceil(n*p/100), counted from one."""
    if not data or not 0 < percentage <= 100:
        raise ValueError("invalid samples or percentile")
    in_order = sorted(data)
    item_index = math.ceil(percentage * len(in_order) / 100) - 1
    return in_order[item_index]


def summary_integers(data: list[int]) -> dict[str, int | float]:
    if not data:
        raise ValueError("there are no samples")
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
