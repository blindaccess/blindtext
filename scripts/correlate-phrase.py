#!/usr/bin/env python3
"""Ubica en el audio crudo del sumidero una frase sintetizada, por correlación cruzada normalizada.

uso: correlate-phrase.py PCM FRASE --desde-ns N --hasta-ns N [--umbral 0.5] [--voz TEXTO]
        [--frecuencia HZ] [--espeak RUTA] [--crudo-inicio-ns N] [--plantilla-ms MS]

PCM es el archivo que deja `recording-sink.py --crudo`: estéreo f32 entrelazado a la frecuencia
del grafo (48 kHz), tal como llega. La hora monotónica del primer cuadro se lee del archivo
`PCM.inicio` (que escribe el mismo grabador) o se pasa con `--crudo-inicio-ns`.

FRASE es el texto que se espera oír. Se sintetiza con `espeak-ng` con la voz y la velocidad por
omisión —las mismas que usa el motor del lector—, se pasa a mono y a la frecuencia del grafo, y se
le recorta el silencio inicial como hace blindtext. Con esa plantilla se calcula la correlación
cruzada normalizada contra el canal izquierdo en la ventana pedida; se informa la hora del máximo
si pasa el umbral.

salida: `inicio_ns=N correlacion=X` si hay correlación, o `sin_correlacion correlacion=X`.

Necesita numpy y espeak-ng. Solo para las mediciones; no lo usa el lector.
"""

from __future__ import annotations

import argparse
import sys

import numpy as np
from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("pcm")
    parser.add_argument("phrase", metavar="frase")
    parser.add_argument("--desde-ns", type=int, required=True)
    parser.add_argument("--hasta-ns", type=int, required=True)
    parser.add_argument("--umbral", type=float, default=0.5, dest="threshold")
    parser.add_argument(
        "--voz", default=None, help="texto alternativo para sintetizar (la plantilla)", dest="voice"
    )
    parser.add_argument("--frecuencia", type=int, default=FREQUENCY_GRAPH, dest="frequency")
    parser.add_argument("--espeak", default="espeak-ng")
    parser.add_argument("--crudo-inicio-ns", type=int, default=None, dest="raw_start_ns")
    parser.add_argument("--plantilla-ms", type=float, default=1000, dest="template_ms")
    parser.add_argument(
        "--voz-espeak",
        default="es-419",
        help="voz de espeak-ng con que se sintetiza",
        dest="speech_espeak",
    )
    parser.add_argument(
        "--completa",
        action="store_true",
        help="la grabación tiene que llegar hasta el final de la ventana",
        dest="whole",
    )
    args = parser.parse_args()
    startup_state = time_start(args.pcm, args.raw_start_ns)
    event_signal = read_raw(args.pcm, args.frequency)
    desde = round((args.desde_ns - startup_state) * args.frequency / 1_000_000_000)
    hasta = round((args.hasta_ns - startup_state) * args.frequency / 1_000_000_000)
    # Without the sound of that time nobody knows if the phrase was there.
    if desde < 0 or (args.whole and hasta > len(event_signal)):
        print("sin_datos (la grabación no cubre la ventana)")
        return 2
    hasta = min(len(event_signal), hasta)
    if hasta <= desde:
        print("sin_datos (ventana fuera del audio)")
        return 2
    template = synthesize(
        args.voice or args.phrase, args.espeak, args.frequency, args.template_ms, args.speech_espeak
    )
    if template.size == 0 or template.size > hasta - desde:
        print("sin_datos (plantilla vacía o más larga que la ventana)")
        return 2
    input_values = correlation(template, event_signal[desde:hasta])
    if input_values.size == 0:
        print("sin_correlacion correlacion=0.000")
        return 1
    item_position = int(np.argmax(input_values))
    greatest = float(input_values[item_position])
    when = startup_state + round((desde + item_position) * 1_000_000_000 / args.frequency)
    if greatest < args.threshold:
        print(f"sin_correlacion correlacion={greatest:.3f}")
        return 1
    print(f"inicio_ns={when} correlacion={greatest:.3f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
