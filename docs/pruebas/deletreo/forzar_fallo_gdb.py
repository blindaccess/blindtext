"""Devuelve un error C en la segunda letra de un proceso propio de prueba."""

import sys
from pathlib import Path

import gdb

sys.path.insert(0, str(Path(__file__).resolve().parent))
from soporte_gdb import Llamada, ejecutar, preparar


class FalloIntermedio(Llamada):
    def __init__(self) -> None:
        super().__init__("espeak_ng_SpeakKeyName", "tecla")
        self.llamadas = 0

    def stop(self) -> bool:
        resultado = super().stop()
        self.llamadas += 1
        if self.llamadas == 2:
            # Simulated return over the own lower one: the second letter is not executed.
            print("BT_INJECT estado=268439807 llamada=2", flush=True)
            gdb.execute("return (int) 0x100010ff")
        return resultado


preparar()
FalloIntermedio()
Llamada("espeak_ng_Synthesize", "texto")
ejecutar()
