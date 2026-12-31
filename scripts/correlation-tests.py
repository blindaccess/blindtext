#!/usr/bin/env python3
"""pruebas sintéticas de `scripts/correlation.py`, sin escritorio ni audio.

uso: correlation-tests.py

Arma señales conocidas con numpy y comprueba que la correlación cruzada normalizada devuelve la
posición exacta del patrón, que no depende del volumen ni del nivel medio, que no encuentra un
patrón ausente y que encuentra el arranque cuando la señal anterior no deja silencio. Termina con
código 1 si alguna comprobación falla. Necesita numpy.
"""

from __future__ import annotations

import sys

import numpy as np
from correlation import FREQUENCY_GRAPH, correlation

SAMPLES = 5 * FREQUENCY_GRAPH  # cinco segundos de audio sintético


def noise(randomness: np.random.Generator, samples: int) -> np.ndarray:
    """ruido suave de banda ancha, como una voz filamentosa, sin silencio."""
    return randomness.normal(0.0, 0.05, samples)


def tone(randomness: np.random.Generator, milliseconds: float) -> np.ndarray:
    """una plantilla con forma: una senoide modulada, de la duración pedida."""
    length = max(1, round(milliseconds * FREQUENCY_GRAPH / 1000))
    time_elapsed = np.arange(length) / FREQUENCY_GRAPH
    modulation = 0.5 + 0.5 * np.sin(2 * np.pi * 7.0 * time_elapsed)
    return (
        0.6 * modulation * np.sin(2 * np.pi * 220.0 * time_elapsed)
        + noise(randomness, length) * 0.1
    )


def locate(template: np.ndarray, pane: np.ndarray) -> tuple[int, float]:
    """posición y altura del máximo de correlación; (−1, 0) si no hay ventana."""
    input_values = correlation(template, pane)
    if input_values.size == 0:
        return -1, 0.0
    item_position = int(np.argmax(input_values))
    return item_position, float(input_values[item_position])


def inspect_state(object_name: str, condition: bool, detail: str) -> bool:
    print(f"{'bien' if condition else 'mal'}: {object_name}: {detail}")
    return condition


def test_phrases_of_arrow() -> bool:
    """la plantilla de cada flecha es la frase anunciada, con el ancestro cuando lo hay.

    Sin esto, la primera flecha después de enfocar la lista se mide unos cientos de milisegundos
    tarde: el lector dice «lista. Elemento 2 …» y la plantilla de solo la fila engancha después del
    ancestro (ver `docs/mediciones/2026-11-20-hito1-1.02.23.md`).
    """
    import importlib.util
    import tempfile
    from pathlib import Path

    file_path = Path(__file__).resolve().parent / "analyze-external-measurement.py"
    spec = importlib.util.spec_from_file_location("analizador", file_path)
    analyzer = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = analyzer
    spec.loader.exec_module(analyzer)
    rows = [
        (
            "prueba blindtext gtk4, ventana. lista. Elemento 1 de la lista de prueba, elemento "
            "de lista"
        ),
        "lista. Elemento 2 de la lista de prueba, elemento de lista",
        "Elemento 3 de la lista de prueba, elemento de lista",
    ]
    line_count = []
    for cause, phrase in enumerate(rows, start=1):
        base = cause * 10_000_000
        line_count += [
            f'dicho: causa={cause} frase="{phrase}"',
            f"marca: etapa=101 nombre=tecla_llegada causa={cause} nanos={base}",
            f"marca: etapa=1 nombre=evento_recibido causa={cause} nanos={base + 1_000_000}",
        ]
    with tempfile.TemporaryDirectory() as directory:
        internal = Path(directory) / "serie.interno"
        internal.write_text("\n".join(line_count) + "\n", encoding="utf-8")
        stated_values = analyzer.phrases_per_arrow(str(internal))
    # The three causes name rows: the first is the session one, and the arrows are the last.
    condition = stated_values == rows and stated_values[-2].startswith("lista. Elemento 2")
    return inspect_state(
        "frases de flecha desde la bitácora",
        condition,
        f"dichas: {stated_values!r}",
    )


def main() -> int:
    randomness = np.random.default_rng(20261118)
    ok = True
    template = tone(randomness, 400)
    item_position = 200_000
    # 1. Exact copy within noise: the maximum must fall on the pattern's sample.
    pane = noise(randomness, SAMPLES)
    pane[item_position : item_position + template.size] += template
    matched_item, ncc = locate(template, pane)
    ok &= inspect_state(
        "copia exacta",
        matched_item == item_position and ncc > 0.95,
        f"posición {matched_item} (esperada {item_position}), ncc {ncc:.3f}",
    )
    # 2. The volume and average level do not change the position or the height.
    another_item = pane * 0.05 + 0.3
    matched_item, ncc = locate(template, another_item)
    ok &= inspect_state(
        "volumen y nivel medio",
        matched_item == item_position and ncc > 0.95,
        f"posición {matched_item}, ncc {ncc:.3f}",
    )
    # 3. Without the pattern, the correlation does not reach the measurement threshold.
    matched_item, ncc = locate(template, noise(randomness, SAMPLES))
    ok &= inspect_state("patrón ausente", ncc < 0.4, f"ncc máximo {ncc:.3f}")
    # 4. The case that matters: the previous signal leaves no silence and the pattern starts right
    #    away.
    background = np.resize(tone(randomness, 200), SAMPLES)
    pane = noise(randomness, SAMPLES) + 0.7 * background
    pane[item_position : item_position + template.size] += template
    matched_item, ncc = locate(template, pane)
    # With the tonal background on top, the best fit shifts by up to half a millisecond.
    ok &= inspect_state(
        "arranque sin silencio previo",
        abs(matched_item - item_position) <= 24 and ncc > 0.8,
        f"posición {matched_item} (esperada {item_position}), ncc {ncc:.3f}",
    )
    # 5. A template longer than the window does not invent a position.
    matched_item, ncc = locate(tone(randomness, 6000), pane)
    ok &= inspect_state(
        "plantilla más larga que la ventana",
        matched_item == -1,
        f"posición {matched_item}, ncc {ncc:.3f}",
    )
    # 6. An arrow's template is the announced phrase, with its ancestor if it had one.
    ok &= test_phrases_of_arrow()
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
