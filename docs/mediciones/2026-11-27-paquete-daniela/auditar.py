"""Audita localmente un paquete PCM, sin leer modelos ni escribir audio."""

from array import array
from collections import Counter
import csv
import hashlib
import json
import math
from pathlib import Path
import sys

ruta = Path(sys.argv[1])
meta = dict(linea.split("=", 1) for linea in (ruta / "manifiesto.txt").read_text().splitlines())
with (ruta / "indice.tsv").open() as archivo:
    entradas = list(csv.DictReader(archivo, delimiter="\t"))
assert meta["formato"] == "f32le" and meta["canales"] == "1" and meta["frecuencia_hz"] == "22050"
assert len({e["clave"] for e in entradas}) == len(entradas) == int(meta["claves"]) == 3406
series = sorted({(int(e["offset_muestras"]), int(e["longitud_muestras"])) for e in entradas})
assert len(series) == int(meta["textos_unicos"]) == 296
clases = Counter(e["clave"].split("/", 1)[0] for e in entradas)
assert clases == {"letra": 66, "digito": 10, "signo": 55, "rol": 131, "estado": 3144}
assert ruta.stat().st_mode & 0o777 == 0o700
assert {p.name for p in ruta.iterdir()} == {"audio.f32le", "indice.tsv", "manifiesto.txt"}
for archivo in ruta.iterdir():
    assert archivo.stat().st_mode & 0o777 == 0o600
digesto = hashlib.sha256()
anterior = 0
with (ruta / "audio.f32le").open("rb") as audio:
    for offset, cantidad in series:
        assert offset == anterior and cantidad > 0
        datos = audio.read(cantidad * 4)
        assert len(datos) == cantidad * 4
        digesto.update(datos)
        pcm = array("f", datos)
        if sys.byteorder != "little":
            pcm.byteswap()
        assert all(math.isfinite(muestra) for muestra in pcm)
        assert any(pcm)
        anterior += cantidad
    assert not audio.read(1)

print(json.dumps({
    "frecuencia_hz": 22050, "claves": len(entradas), "claves_por_clase": clases,
    "segmentos_unicos": len(series), "muestras": anterior,
    "min_muestras_por_segmento": min(n for _, n in series),
    "max_muestras_por_segmento": max(n for _, n in series),
    "audio_sha256": digesto.hexdigest(),
    "indice_sha256": hashlib.sha256((ruta / "indice.tsv").read_bytes()).hexdigest(),
}, ensure_ascii=False, indent=2))
