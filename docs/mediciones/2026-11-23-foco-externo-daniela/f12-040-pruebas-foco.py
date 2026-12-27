#!/usr/bin/env python3
"""Fixtures del auditor externo con PCM estéreo y reloj de monitor a saltos."""
from array import array
import csv
import io
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

AUDITOR = Path(__file__).with_name("f12-040-foco-externo.py")
INICIO = 100_000_000_000
NS_MS = 1_000_000


def escribir_fixture(prefijo):
    rutas = ("entrada", "aceptar", "cancelar", "entrada", "aceptar")
    nombres = (
        "rol=text_box nombre=''", "rol=button nombre='Aceptar'", "rol=button nombre='Cancelar'",
        "rol=error:2 nombre='?'", "rol=button nombre='Aceptar'",
    )
    tiempos = (100, 1000, 2000, 3000, 4000)
    eventos = [
        f"evento n={n} ns={INICIO + tiempo * NS_MS} remitente=:1.1 ruta=/ar/blindtext/PruebaGtk4/{ruta}\n"
        f"objeto n={n} {nombre}\n"
        for n, (tiempo, ruta, nombre) in enumerate(zip(tiempos, rutas, nombres), start=1)
    ]
    prefijo.with_suffix(".eventos").write_text("".join(eventos))
    marcas = ["motor_voz: nombre=daniela\n"]
    for causa, ms, frase in ((17, 1000, "Aceptar, botón"), (23, 2000, "Cancelar, botón"), (25, 3000, "texto")):
        marcas.append(f'dicho: causa={causa} frase="{frase}"\n')
        marcas.append(f"marca: etapa=1 nombre=evento_recibido causa={causa} nanos={(ms - 50) * NS_MS}\n")
        marcas.append(f"marca: etapa=8 nombre=primer_cuadro_audible causa={causa} nanos={ms * NS_MS}\n")
    prefijo.with_suffix(".interno").write_text("".join(marcas) + "marcas_perdidas: cantidad=0\n")
    ventanas = ((1040, 1070), (1950, 2010), (2050, 2070), (3200, 3220))
    tramos = [
        f"tramo ns_inicio={INICIO + inicio * NS_MS} ns_fin={INICIO + fin * NS_MS}\n"
        for inicio, fin in ventanas
    ]
    prefijo.with_suffix(".tramos").write_text("".join(tramos))
    pcm = array("f", [0.0]) * (4100 * 96)
    for inicio, fin in ventanas:
        pcm[inicio * 96:fin * 96] = array("f", [0.25]) * ((fin - inicio) * 96)
    if sys.byteorder != "little":
        pcm.byteswap()
    prefijo.with_suffix(".pcm").write_bytes(pcm.tobytes())
    Path(str(prefijo) + ".pcm.inicio").write_text(str(INICIO))


def ejecutar(prefijo, *opciones):
    return subprocess.run(
        [sys.executable, str(AUDITOR), *opciones, str(prefijo)],
        check=True, capture_output=True, text=True,
    )


class Auditor(unittest.TestCase):
    def test_conserva_solo_el_inicio_limpio_y_reporta_tres_desajustes(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "foco"
            escribir_fixture(prefijo)
            informe, = json.loads(ejecutar(prefijo, "--eventos", "5").stdout)
            self.assertEqual(informe["pares"], 3)
            self.assertEqual(informe["residuo_max_relojes_ms"], 0.0)
            self.assertEqual(informe["eventos_faltantes"], 1)
            self.assertEqual(informe["resumen"]["n"], 1)
            self.assertEqual(informe["resumen"]["n_con_cotejo_pcm"], 1)
            self.assertEqual(informe["resumen"]["p50_ms"], 40.0)
            self.assertEqual(informe["resumen"]["estados"], {
                "valida": 1, "audio_previo": 1, "primer_tramo_fuera_del_margen": 1, "sin_causa": 1,
            })
            limpia, previo, tardia, ausente = informe["muestras"]
            self.assertFalse(limpia["pcm_senal_en_previa_con_guarda"])
            self.assertTrue(previo["pcm_senal_en_previa_con_guarda"])
            self.assertEqual(tardia["objeto"], "texto")
            self.assertIsNone(ausente["externa_ms"])

    def test_csv_preserva_las_filas_descartadas(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "serie"
            escribir_fixture(prefijo)
            filas = list(csv.DictReader(io.StringIO(ejecutar(prefijo, "--csv").stdout)))
            self.assertEqual(len(filas), 4)
            self.assertEqual(filas[0]["serie"], "serie")
            self.assertEqual(filas[0]["externa_ms"], "40.0")
            self.assertEqual(filas[1]["estado"], "audio_previo")
            self.assertEqual(filas[1]["externa_ms"], "")

    def test_desalineacion_pcm_se_informa_sin_forzar_el_cotejo(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "foco"
            escribir_fixture(prefijo)
            prefijo.with_suffix(".pcm").write_bytes(bytes(4100 * 384))
            informe, = json.loads(ejecutar(prefijo).stdout)
            self.assertFalse(informe["pcm"]["escala_ordinal"])
            self.assertEqual(informe["resumen"]["n"], 1)
            self.assertEqual(informe["resumen"]["n_con_cotejo_pcm"], 0)


if __name__ == "__main__":
    unittest.main()
