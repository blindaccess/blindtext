#!/usr/bin/env python3
"""Pruebas sintéticas de f12-040-auditar-marcas.py sobre archivos de captura."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

AUDITOR = Path(__file__).with_name("f12-040-auditar-marcas.py")
NS = 1_000_000


def tecla(numero, hora, simbolo):
    return f"tecla n={numero} ns={hora * NS} simbolo={simbolo}\n"


def marca(causa, etapa, hora):
    return f"marca: etapa={etapa} nombre=fixture causa={causa} nanos={hora * NS}\n"


def marcas_tecla(causa, llegada, escenario, demora, omitida):
    if escenario == "corte":
        subida, callback = (3, 2) if causa == 1 else (1, demora)
        lineas = marca(causa, 101, llegada) + marca(causa, 102, llegada + subida)
        return lineas if omitida else lineas + marca(causa, 103, llegada + callback)
    lineas = marca(causa, 111, llegada) + marca(causa, 112, llegada + 1) + marca(causa, 113, llegada + 2)
    return lineas if omitida else lineas + marca(causa, 114, llegada + demora)


def guardar_serie(prefijo, escenario, motor, ritmo, demora):
    base = 1000
    teclas = tecla(1, base + 100, 0xFF1B) + tecla(2, base + 105, 0xFFE9) + tecla(3, base + 110, 0xFF09)
    interno = f"motor_voz: nombre={motor}\n" + marcas_tecla(90, 100, escenario, 8, False)
    if escenario != "corte":
        teclas += "tecleo: inicio ns=1400000000 caracteres=12\n"
    for indice in range(12):
        simbolo = 0x61 if escenario == "corte" else ord("a") + indice
        hora = 700 + indice * ritmo
        if escenario == "corte":
            teclas += f"orden ns={(base + hora) * NS - 20} tecla={simbolo}\n"
        teclas += tecla(indice + 4, base + hora, simbolo)
        interno += marcas_tecla(indice + 1, hora, escenario, demora, omitida=indice == 3)
    cierre = 700 + 12 * ritmo + 2000
    teclas += tecla(16, base + cierre, 0xFF63)
    teclas += f"orden ns={(base + cierre + 10) * NS - 20} tecla=113\n"
    teclas += tecla(17, base + cierre + 10, ord("q"))
    interno += marcas_tecla(99, cierre + 10, escenario, 8, False)
    prefijo.with_suffix(".teclas").write_text(teclas)
    prefijo.with_suffix(".interno").write_text(interno + "marcas_perdidas: cantidad=0\n")


def ejecutar(escenario, *prefijos):
    return subprocess.run(
        [sys.executable, str(AUDITOR), "--escenario", escenario, *map(str, prefijos)],
        check=False, capture_output=True, text=True,
    )


class Auditor(unittest.TestCase):
    def test_corte_excluye_preparacion_y_cierre_y_preserva_orden_de_sellos(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "corte"
            guardar_serie(prefijo, "corte", "daniela", 1200, 10)
            resultado = ejecutar("corte", prefijo)
            self.assertEqual(resultado.returncode, 0, resultado.stderr)
            informe = json.loads(resultado.stdout)
            serie, = informe["series"]
            self.assertEqual([m["causa"] for m in serie["muestras"]], list(range(1, 13)))
            self.assertEqual(serie["alineacion"]["llegadas_internas_fuera_de_serie"], 2)
            resumen = informe["motores"]["daniela"]
            self.assertEqual(resumen["tecla_a_generacion_ms"]["n"], 12)
            self.assertEqual(resumen["tecla_a_callback_ms"]["n"], 11)
            self.assertEqual(resumen["sin_marca_final"], 1)
            self.assertEqual(resumen["callback_antes_de_marca_generacion"], 1)

    def test_eco_compara_denominadores_y_omite_el_plazo_del_ultimo(self):
        with TemporaryDirectory() as temporal:
            primer = Path(temporal) / "daniela"
            segundo = Path(temporal) / "espeak"
            guardar_serie(primer, "eco12", "daniela", 83, 120)
            guardar_serie(segundo, "eco12", "espeak", 83, 17)
            resultado = ejecutar("eco12", primer, segundo)
            self.assertEqual(resultado.returncode, 0, resultado.stderr)
            informe = json.loads(resultado.stdout)
            self.assertEqual(informe["motores"]["espeak"]["a_tiempo"], 10)
            self.assertEqual(informe["motores"]["daniela"]["a_tiempo"], 0)
            for serie in informe["series"]:
                self.assertEqual(serie["resumen"]["confirmadas"], 12)
                self.assertEqual(serie["resumen"]["con_plazo"], 11)
                self.assertEqual(serie["muestras"][-1]["causa"], 12)
                self.assertIsNone(serie["muestras"][-1]["antes_de_siguiente"])

    def test_rechaza_llegada_interna_ausente_en_vez_de_correr_las_causas(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "eco"
            guardar_serie(prefijo, "eco15", "espeak", 667, 17)
            interno = prefijo.with_suffix(".interno")
            actual = interno.read_text()
            interno.write_text(actual.replace(marca(5, 111, 700 + 4 * 667), ""))
            resultado = ejecutar("eco15", prefijo)
            self.assertEqual(resultado.returncode, 2)
            self.assertIn("alineación inequívoca", resultado.stderr)

    def test_rechaza_traza_truncada(self):
        with TemporaryDirectory() as temporal:
            prefijo = Path(temporal) / "eco"
            guardar_serie(prefijo, "eco15", "espeak", 667, 17)
            interno = prefijo.with_suffix(".interno")
            interno.write_text(interno.read_text().replace("marcas_perdidas: cantidad=0\n", ""))
            resultado = ejecutar("eco15", prefijo)
            self.assertEqual(resultado.returncode, 2)
            self.assertIn("falta cierre de marcas", resultado.stderr)


if __name__ == "__main__":
    unittest.main()
