"""Fixtures locales: sin audio, procesos nativos ni PipeWire."""
from __future__ import annotations

import csv
import io
import unittest

from primer_pcm import Registro
import traza_componentes as t


def fixture():
    registros, filas = [], []
    for secuencia in range(1, 26):
        base = secuencia * 1_000_000
        fase = "inicial" if secuencia == 1 else "calentamiento" if secuencia <= 5 else "medicion"
        registros.append(Registro(secuencia, fase, base, base + 105, 105, 22050, 128, 128, 128))
        fila = dict.fromkeys(t.CABECERA, 0)
        fila.update(zip(t.EVENTOS, (base + n for n in (
            10, 65, 20, 30, 40, 120, 50, 60, 110, 70, 115, 90, 100, 55, 80))))
        fila.update(secuencia=secuencia, callbacks_espeak=2, muestras_espeak=136,
                    primer_bloque_espeak=128, primera_senal_espeak_indice=8,
                    callbacks_pipewire=4, primera_senal_pipewire_indice=0,
                    sintetizadas=128, aceptadas=128, copiadas=128,
                    pw_primer_buffer=64, pw_buffer_min=64, pw_buffer_max=64,
                    pw_buffer_primera_senal=64, pw_indice_en_buffer_primera_senal=0,
                    recortadas_iniciales=8)
        filas.append(fila)
    return registros, filas


def texto(filas, cabecera=t.CABECERA):
    salida = io.StringIO()
    escritor = csv.DictWriter(salida, fieldnames=cabecera)
    escritor.writeheader()
    escritor.writerows(filas)
    return salida.getvalue()


class Pruebas(unittest.TestCase):
    def test_positivo_permite_carreras_postpublicacion_y_retorno(self):
        registros, filas = fixture()
        resumen = t.resumir(t.analizar(texto(filas), registros), registros)
        self.assertTrue(resumen["traza_validada"])
        self.assertEqual(resumen["causas"], 25)
        self.assertEqual([resumen["grupos"][f]["total_camino"]["muestras"]
                          for f in ("inicial", "calentamiento", "medicion")], [1, 4, 20])
        for d in resumen["causas_detalle"]:
            self.assertEqual(d["recortadas_iniciales_frames"], 8)
            self.assertEqual(d["ceros_pcm_conservado_frames"], 0)
            self.assertEqual(d["ns"]["total_camino"], 90)
            self.assertEqual(d["ns"]["primer_pcm_a_senal"], 10)
            self.assertEqual(d["ceros_iniciales_ns_exactos"],
                             {"numerador": 160_000_000, "denominador": 441})

    def test_nearest_rank_veinte_calientes(self):
        resumen = t.estadisticas(list(range(1, 21)))
        self.assertEqual((resumen["p50_ns"], resumen["p95_ns"], resumen["p99_ns"]), (10, 19, 20))

    def test_rechaza_evento_ausente_y_relacion_invertida(self):
        for campo, valor in (("primera_senal_pipewire_ns", ""),
                             ("despues_iniciar_ns", 1_000_075),
                             ("antes_publicacion_ns", 1_000_080),
                             ("antes_aceptacion_ns", 1_000_095)):
            registros, filas = fixture()
            filas[0][campo] = valor
            with self.subTest(campo=campo), self.assertRaises(ValueError):
                t.analizar(texto(filas), registros)

    def test_rechaza_ids_totales_indices_duplicadas_y_dimensiones(self):
        casos = (("secuencia", 2), ("muestras_espeak", 129), ("aceptadas", 127),
                 ("recortadas_iniciales", 9), ("recortadas_iniciales", 0),
                 ("primera_senal_pipewire_indice", 9), ("primera_senal_espeak_indice", 128),
                 ("pw_indice_en_buffer_primera_senal", 64), ("pw_buffer_min", 0),
                 ("pw_buffer_max", 4097), ("pw_primer_buffer", 65),
                 ("callbacks_pipewire", 1), ("callbacks_espeak", 0),
                 ("duplicadas", 1), ("errores_globales", 1))
        for campo, valor in casos:
            registros, filas = fixture()
            filas[0][campo] = valor
            with self.subTest(campo=campo), self.assertRaises(ValueError):
                t.analizar(texto(filas), registros)

    def test_rechaza_serie_parcial_columna_extra_y_csv_historico_distinto(self):
        registros, filas = fixture()
        with self.assertRaises(ValueError):
            t.analizar(texto(filas[:-1]), registros)
        with self.assertRaises(ValueError):
            t.analizar(texto(filas, t.CABECERA + ("extra",)), registros)
        registros[0] = Registro(1, "inicial", 1_000_000, 1_000_105, 105, 22050, 127, 127, 127)
        with self.assertRaises(ValueError):
            t.analizar(texto(filas), registros)

    def test_cero_frames_iniciales_es_valido(self):
        registros, filas = fixture()
        for fila in filas:
            fila["recortadas_iniciales"] = 0
            fila["muestras_espeak"] = fila["sintetizadas"]
            for campo in ("primera_senal_espeak_indice", "primera_senal_pipewire_indice",
                          "pw_indice_en_buffer_primera_senal"):
                fila[campo] = 0
        resumen = t.resumir(t.analizar(texto(filas), registros), registros)
        self.assertEqual(resumen["causas_detalle"][0]["ceros_iniciales_ns_exactos"],
                         {"numerador": 0, "denominador": 1})

    def test_prefijo_largo_cruza_bloques_y_no_admite_recorte_con_senal_restante(self):
        registros, filas = fixture()
        for fila in filas:
            fila["muestras_espeak"] = 128 + 859
            fila["recortadas_iniciales"] = 859
            fila["primera_senal_espeak_indice"] = 859
        resumen = t.resumir(t.analizar(texto(filas), registros), registros)
        self.assertEqual(resumen["causas_detalle"][0]["ceros_pcm_conservado_frames"], 0)
        filas[0]["recortadas_iniciales"] = 858
        filas[0]["muestras_espeak"] = 986
        filas[0]["primera_senal_pipewire_indice"] = 1
        filas[0]["pw_indice_en_buffer_primera_senal"] = 1
        with self.assertRaises(ValueError):
            t.analizar(texto(filas), registros)


if __name__ == "__main__":
    unittest.main()
