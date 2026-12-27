#!/usr/bin/python3
"""Resume las corridas de `measure-toolkit-round-trips.sh` (f06.030 y f06.031).

uso: scripts/summarize-toolkit-trips.py DIRECTORIO [--blindtext RUTA_AL_BINARIO]

Por cada toolkit y recorrido escribe una línea con: para blindtext, los focos y los viajes del
cierre de `hablar-foco`, los aciertos del espejo del toolkit, de la tecla al primer cuadro audible
medido desde afuera (tramos del sumidero) y de evento recibido a primer cuadro audible medido por
las marcas internas; para orca, solo la medición externa. Los percentiles usan el rango más cercano.
"""
from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ANALYZER = Path(__file__).with_name("analyze-external-measurement.py")


def external_item(name_prefix: Path, traversal: str) -> str:
    output_result = subprocess.run(
        [sys.executable, "-I", str(ANALYZER), "--escenario", traversal, f"x={name_prefix}", "--calibracion-ms", "0"],
        capture_output=True, text=True, check=False).stdout
    for text_line in output_result.splitlines():
        if text_line.strip().startswith("agregado:"):
            return text_line.strip().removeprefix("agregado: ")
    return "sin datos"


def internal(name_prefix: Path, binary: str | None) -> list[str]:
    file_path = Path(f"{name_prefix}.interno")
    if not file_path.exists():
        return []
    spoken_text = file_path.read_text(encoding="utf-8", errors="replace")
    end_point = re.search(r"^hablar_foco_fin:.*$", spoken_text, re.M)
    data_fields = dict(re.findall(r"(\w+)=(\S+)", end_point.group(0))) if end_point else {}
    outcome = [f"focos={data_fields.get('focos', '?')} viajes={data_fields.get('viajes', '?')} "
                 f"lotes_cancelados={data_fields.get('lotes_cancelados', '?')}"]
    for text_line in spoken_text.splitlines():
        if text_line.startswith("aciertos_espejo:"):
            outcome.append(text_line)
    if binary:
        lat = subprocess.run([binary, "diagnostico", "latencia", str(file_path)],
                             capture_output=True, text=True, check=False).stdout
        for text_line in lat.splitlines():
            if text_line.startswith("punta_a_punta:"):
                outcome.append(text_line)
    return outcome


def main() -> int:
    call_arguments = sys.argv[1:]
    if not call_arguments:
        print(__doc__)
        return 2
    directory = Path(call_arguments[0])
    binary = call_arguments[2] if len(call_arguments) >= 3 and call_arguments[1] == "--blindtext" else None
    for keycaps in sorted(directory.glob("*.teclas")):
        name_prefix = keycaps.with_suffix("")
        toolkit, traversal, subject = name_prefix.name.split("-")
        print(f"== {name_prefix.name}")
        print(f"  externo (tecla a primer sonido): {external_item(name_prefix, traversal)}")
        for text_line in internal(name_prefix, binary):
            print(f"  {text_line}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
