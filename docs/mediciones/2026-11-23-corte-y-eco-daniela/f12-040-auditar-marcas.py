#!/usr/bin/env python3
"""Resume latencias internas por causa de f12.040. Solo necesita Python 3.10+.

Corte: 101 (tecla en lector) a 102 (generación subida) y 103 (callback
reconoció el cambio de generación). Puede ocurrir que 103 preceda a 102
si el callback corre antes de que el hilo de entrada escriba su marca.
La etapa 103 existe aunque ya hubiera silencio. No mide el sumidero.

Eco: 111 (tecla en lector) a 114 (primera muestra no nula del callback
atribuida a la causa), con cobertura de 112 (confirmación) y 113 (orden).
El plazo termina en la llegada interna siguiente. El último carácter
no tiene plazo. Si falta 114, el carácter no figura como a tiempo.

Foco: 1 (lazo recibe evento) a 8 (primera muestra no nula del callback).
El piloto utiliza las frases de los controles del fixture como selector.
"""
import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
import math
from pathlib import Path
import re
from statistics import median

FOCO = (1, 8)
CORTE = (101, 102, 103)
ECO = (111, 112, 113, 114)
ETAPAS = set(FOCO + CORTE + ECO)
TECLAS_IGNORADAS = {0xFF63, ord("q")}
FRASES_PILOTO = ("Aceptar, botón", "Cancelar, botón", "texto")
TOLERANCIA_NS = 10_000_000


@dataclass(frozen=True)
class Tecla:
    numero: int
    simbolo: int
    envio: int


@dataclass(frozen=True)
class Traza:
    motor: str
    marcas: dict[int, dict[int, int]]
    dichos: dict[int, str]
    audio_cortes: dict[str, int] | None
    cuanto_efectivo: dict[str, int] | None


def campos_numericos(linea):
    return {clave: int(valor) for clave, valor in re.findall(r"(\w+)=(\d+)", linea)}


def leer_traza(prefijo):
    marcas = defaultdict(dict)
    dichos = {}
    motor = None
    perdidas = None
    audio_cortes = None
    cuanto_efectivo = None
    for linea in Path(prefijo + ".interno").read_text().splitlines():
        if linea.startswith("motor_voz: nombre="):
            motor = linea.partition("=")[2].strip('"')
        elif linea.startswith("marcas_perdidas: "):
            perdidas = campos_numericos(linea)["cantidad"]
        elif linea.startswith("audio_cortes: "):
            audio_cortes = campos_numericos(linea)
        elif linea.startswith("cuanto_efectivo: "):
            cuanto_efectivo = campos_numericos(linea)
        elif linea.startswith("dicho: "):
            encabezado, _, frase = linea.partition(" frase=")
            causa = campos_numericos(encabezado)["causa"]
            dichos.setdefault(causa, json.loads(frase) if frase.startswith('"') else frase)
        elif linea.startswith("marca: "):
            campos = campos_numericos(linea)
            etapa, causa = campos["etapa"], campos["causa"]
            if etapa in ETAPAS:
                if etapa in marcas[causa]:
                    raise ValueError(f"etapa {etapa} repetida en causa {causa}")
                marcas[causa][etapa] = campos["nanos"]
    if motor not in ("daniela", "espeak"):
        raise ValueError("la traza no acredita un motor efectivo")
    if perdidas != 0:
        raise ValueError(f"falta cierre de marcas o hay marcas perdidas ({perdidas})")
    return Traza(motor, marcas, dichos, audio_cortes, cuanto_efectivo)


def leer_teclas(prefijo, escenario, esperadas, simbolo_corte):
    lineas = Path(prefijo + ".teclas").read_text().splitlines()
    teclas = []
    orden = None
    eco_iniciado = False
    for linea in lineas:
        if linea.startswith("tecleo: inicio"):
            eco_iniciado = True
            declaradas = campos_numericos(linea)["caracteres"]
            if escenario != "corte" and declaradas != esperadas:
                raise ValueError(f"el tecleo declara {declaradas} caracteres, se esperaban {esperadas}")
        elif linea.startswith("orden "):
            orden = campos_numericos(linea)["tecla"]
        elif linea.startswith("tecla "):
            campos = campos_numericos(linea)
            simbolo = campos["simbolo"]
            if len(teclas) == esperadas and simbolo in TECLAS_IGNORADAS:
                break
            es_corte = orden == simbolo == simbolo_corte
            es_eco = eco_iniciado and orden is None and ord("a") <= simbolo <= ord("z")
            es_del_escenario = es_corte if escenario == "corte" else es_eco
            if es_del_escenario:
                teclas.append(Tecla(campos["n"], simbolo, campos["ns"]))
            orden = None
    if len(teclas) != esperadas:
        raise ValueError(f"se registraron {len(teclas)} teclas del escenario, se esperaban {esperadas}")
    if any(act.envio <= ant.envio for ant, act in zip(teclas, teclas[1:])):
        raise ValueError("las teclas no tienen horas crecientes")
    if escenario != "corte":
        simbolos_esperados = [ord("a") + indice % 26 for indice in range(esperadas)]
        if [tecla.simbolo for tecla in teclas] != simbolos_esperados:
            raise ValueError("las teclas registradas no siguen la secuencia del conductor")
    return teclas


def alinear(teclas, marcas, etapa):
    """Empareja el bloque interno de llegadas cuya cadencia reproduce la inyección."""
    llegadas = sorted((horas[etapa], causa) for causa, horas in marcas.items() if etapa in horas)
    cantidad = len(teclas)
    candidatos = []
    for inicio in range(len(llegadas) - cantidad + 1):
        seleccion = llegadas[inicio:inicio + cantidad]
        desfases = [tecla.envio - hora for tecla, (hora, _) in zip(teclas, seleccion)]
        centro = median(desfases)
        residuo = max(abs(desfase - centro) for desfase in desfases)
        if residuo <= TOLERANCIA_NS:
            candidatos.append((seleccion, residuo))
    if len(candidatos) != 1:
        raise ValueError(
            f"no hay alineación inequívoca: {len(candidatos)} bloques válidos "
            f"para {cantidad} teclas y {len(llegadas)} llegadas internas"
        )
    seleccion, residuo = candidatos[0]
    return [causa for _, causa in seleccion], residuo / 1e6, len(llegadas) - cantidad


def diferencia(horas, inicio, fin):
    if inicio not in horas or fin not in horas:
        return None
    return (horas[fin] - horas[inicio]) / 1e6


def muestra_corte(horas):
    return {
        "tecla_a_generacion_ms": diferencia(horas, 101, 102),
        "tecla_a_callback_ms": diferencia(horas, 101, 103),
        "generacion_a_callback_ms": diferencia(horas, 102, 103),
    }


def muestra_eco(horas, siguiente):
    audible = horas.get(114)
    return {
        "confirmada": 112 in horas,
        "orden": 113 in horas,
        "tecla_a_confirmacion_ms": diferencia(horas, 111, 112),
        "tecla_a_orden_ms": diferencia(horas, 111, 113),
        "tecla_a_callback_ms": diferencia(horas, 111, 114),
        "plazo_ms": None if siguiente is None else (siguiente - horas[111]) / 1e6,
        "antes_de_siguiente": None if siguiente is None else audible is not None and audible < siguiente,
    }


def resumir_ms(muestras, campo):
    valores = sorted(m[campo] for m in muestras if m[campo] is not None)
    if not valores:
        return {"n": 0}
    cantidad = len(valores)
    percentiles = {f"p{p}": valores[math.ceil(cantidad * p / 100) - 1] for p in (50, 95, 99)}
    return {"n": cantidad, "min": valores[0], **percentiles, "max": valores[-1]}


def resumir(muestras, escenario):
    campo_callback = "evento_a_callback_ms" if escenario == "foco" else "tecla_a_callback_ms"
    totales = {"eventos": len(muestras), campo_callback: resumir_ms(muestras, campo_callback)}
    if escenario == "corte":
        totales["tecla_a_generacion_ms"] = resumir_ms(muestras, "tecla_a_generacion_ms")
        totales["generacion_a_callback_ms"] = resumir_ms(muestras, "generacion_a_callback_ms")
        totales["callback_antes_de_marca_generacion"] = sum(
            m["generacion_a_callback_ms"] is not None and m["generacion_a_callback_ms"] < 0
            for m in muestras
        )
    elif escenario.startswith("eco"):
        totales["confirmadas"] = sum(m["confirmada"] for m in muestras)
        totales["ordenes"] = sum(m["orden"] for m in muestras)
        totales["con_plazo"] = sum(m["antes_de_siguiente"] is not None for m in muestras)
        totales["a_tiempo"] = sum(m["antes_de_siguiente"] is True for m in muestras)
        for campo in ("plazo_ms", "tecla_a_confirmacion_ms", "tecla_a_orden_ms"):
            totales[campo] = resumir_ms(muestras, campo)
    totales["sin_marca_final"] = totales["eventos"] - totales[campo_callback]["n"]
    return totales


def informe_foco(traza, frases):
    muestras = [
        {
            "causa": causa,
            "frase": frase,
            "evento_a_callback_ms": diferencia(traza.marcas.get(causa, {}), 1, 8),
        }
        for causa, frase in traza.dichos.items()
        if frase in frases
    ]
    if not muestras:
        raise ValueError("las frases de foco no aparecen en la traza")
    return muestras, {}


def informe_teclas(prefijo, traza, args):
    etapa = 101 if args.escenario == "corte" else 111
    teclas = leer_teclas(prefijo, args.escenario, args.eventos, args.tecla_corte)
    causas, residuo, fuera = alinear(teclas, traza.marcas, etapa)
    muestras = []
    for indice, (tecla, causa) in enumerate(zip(teclas, causas)):
        horas = traza.marcas[causa]
        if args.escenario == "corte":
            resultado = muestra_corte(horas)
        else:
            causa_siguiente = causas[indice + 1] if indice + 1 < len(causas) else None
            siguiente = traza.marcas[causa_siguiente][etapa] if causa_siguiente is not None else None
            resultado = muestra_eco(horas, siguiente)
        muestras.append({"n": tecla.numero, "simbolo": f"0x{tecla.simbolo:x}", "causa": causa, **resultado})
    return muestras, {"residuo_max_ms": residuo, "llegadas_internas_fuera_de_serie": fuera}


def informar(prefijo, args):
    traza = leer_traza(prefijo)
    if args.escenario == "foco":
        muestras, alineacion = informe_foco(traza, args.frase_foco or FRASES_PILOTO)
    else:
        muestras, alineacion = informe_teclas(prefijo, traza, args)
    return {
        "serie": prefijo,
        "motor": traza.motor,
        "resumen": resumir(muestras, args.escenario),
        "alineacion": alineacion,
        "audio_cortes": traza.audio_cortes,
        "cuanto_efectivo": traza.cuanto_efectivo,
        "muestras": muestras,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--escenario", choices=("corte", "eco15", "eco12", "foco"), required=True)
    parser.add_argument("--eventos", type=int, default=12, help="cantidad esperada de teclas por serie")
    parser.add_argument("--tecla-corte", type=lambda valor: int(valor, 16), default=0x61)
    parser.add_argument("--frase-foco", action="append", help="frase exacta de un control incluido")
    parser.add_argument("prefijos", nargs="+")
    args = parser.parse_args()
    if args.eventos < 2:
        parser.error("--eventos debe ser al menos 2")
    series = []
    por_motor = defaultdict(list)
    for prefijo in args.prefijos:
        try:
            informe = informar(prefijo, args)
        except (ValueError, KeyError, OSError) as error:
            parser.error(f"{prefijo}: {error}")
        series.append(informe)
        por_motor[informe["motor"]].extend(informe["muestras"])
    agregados = {motor: resumir(muestras, args.escenario) for motor, muestras in sorted(por_motor.items())}
    informe = {"escenario": args.escenario, "motores": agregados, "series": series}
    print(json.dumps(informe, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
