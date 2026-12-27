"""Observa llamadas nativas de un proceso propio; no evalúa pronunciación."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from soporte_gdb import Llamada, ejecutar, preparar

preparar()
Llamada("espeak_ng_SpeakKeyName", "tecla")
Llamada("espeak_ng_Synthesize", "texto")
ejecutar()
