import json
import unittest

import comprobar_fallo as f
import comprobar_traza as c


def preparacion() -> str:
    return "BT_CALL " + json.dumps({"operacion": "texto", "texto": "a", "hilo": "preparador"})


def traza() -> str:
    lineas = [preparacion()]
    for fase in c.ORDEN:
        lineas.append("BT_PHASE_BEGIN " + fase)
        for operacion, texto in c.ESPERADOS[fase]:
            registro = {"operacion": operacion, "texto": texto, "hilo": "hilo_voz"}
            lineas.append("BT_CALL " + json.dumps(registro))
        lineas.append("BT_PHASE_END " + fase + " muestras=123 finito=true no_cero=true")
    lineas.append("BT_PROCESS_EXIT 0")
    return "\n".join(lineas)


class Traza(unittest.TestCase):
    def test_traza_completa_y_combinante_conservado(self) -> None:
        resultado = c.analizar(traza())
        self.assertEqual(resultado["fases"]["ordinario"]["llamadas"][-1], ("tecla", "\u0301"))

    def test_omite_duplica_o_cambia_llamada(self) -> None:
        base = traza().splitlines()
        for mutada in (
            base[:2] + base[3:],
            base[:3] + base[2:],
            base[:2] + [base[2].replace('"a"', '"z"')] + base[3:],
        ):
            with self.assertRaises(ValueError):
                c.analizar("\n".join(mutada))

    def test_rechaza_hilo_ajeno(self) -> None:
        with self.assertRaises(ValueError):
            c.analizar(traza().replace('"hilo_voz"', '"main"', 1))

    def test_rechaza_incompleta_y_pcm_invalido(self) -> None:
        for dato in (
            "\n".join(traza().splitlines()[1:]),
            traza().replace('"hilo": "preparador"', '"hilo": "hilo_voz"', 1),
            preparacion() + "\n" + traza(),
            traza().rsplit("\n", 1)[0],
            traza().replace("muestras=123", "muestras=0", 1),
            traza().replace("finito=true", "finito=false", 1),
        ):
            with self.assertRaises(ValueError):
                c.analizar(dato)


def traza_fallo() -> str:
    pasos = []
    for paso in f.ESPERADO:
        if paso == "BT_PREPARACION":
            pasos.append(preparacion())
        elif isinstance(paso, tuple):
            registro = {"operacion": paso[0], "texto": paso[1], "hilo": "hilo_voz"}
            pasos.append("BT_CALL " + json.dumps(registro))
        elif paso == "BT_PHASE_END recuperacion":
            pasos.append(paso + " muestras=123 finito=true no_cero=true")
        else:
            pasos.append(paso)
    return "\n".join(pasos)


class FalloIntermedio(unittest.TestCase):
    def test_error_y_recuperacion_completos(self) -> None:
        self.assertEqual(f.analizar(traza_fallo())["muestras_recuperacion"], 123)

    def test_rechaza_sufijo_duplicados_y_error_distinto(self) -> None:
        base = traza_fallo()
        c_extra = 'BT_CALL {"operacion":"tecla","texto":"c","hilo":"hilo_voz"}\n'
        for mutada in (
            base.replace("BT_FAULT_NOTICE", c_extra + "BT_FAULT_NOTICE", 1),
            base.replace("BT_FAULT_DONE", "BT_FAULT_DONE avisos=1 duplicados=0\nBT_FAULT_DONE"),
            base.replace("268439807", "268439808", 1),
        ):
            with self.assertRaises(ValueError):
                f.analizar(mutada)

    def test_rechaza_sin_inyeccion_sin_fin_y_recuperacion_silenciosa(self) -> None:
        base = traza_fallo()
        for mutada in (
            "\n".join(base.splitlines()[1:]),
            base.replace('"hilo": "preparador"', '"hilo": "hilo_voz"', 1),
            preparacion() + "\n" + base,
            base.replace("BT_INJECT estado=268439807 llamada=2\n", ""),
            base.rsplit("\n", 1)[0],
            base.replace("muestras=123", "muestras=0"),
        ):
            with self.assertRaises(ValueError):
                f.analizar(mutada)


if __name__ == "__main__":
    unittest.main()
