#!/usr/bin/env python3
"""Asocia focos de la prueba GTK4 con inicios del monitor estéreo.

El reloj del monitor es el del grabador, no el de una salida física.
Las causas solo corroboran la identidad y acotan la ventana. El inicio
externo se toma del primer tramo posterior al evento con silencio previo.
El PCM comprueba el borde y el silencio sin una plantilla sintetizada.
"""
from array import array
from collections import Counter
import csv
from dataclasses import dataclass
import json
import math
from pathlib import Path
import re
from statistics import median
import sys
import argparse

NS_MS = 1_000_000
FRECUENCIA = 48_000
APP = "/ar/blindtext/PruebaGtk4/"
SILENCIO_PREVIO_MS = 100
RESIDUO_MAX_RELOJES_MS = 5
MARGEN_CALLBACK_MS = 50
INCERTIDUMBRE_PCM_MS = 25
FRASES = {"Aceptar, botón": "Aceptar", "Cancelar, botón": "Cancelar", "texto": "texto"}


@dataclass(frozen=True)
class Evento:
    n: int
    ns: int
    ruta: str
    objeto: str | None


@dataclass(frozen=True)
class Causa:
    n: int
    ns: int
    objeto: str
    cuadro: int | None


def leer_eventos(prefijo):
    origen = Path(prefijo + ".eventos").read_text().splitlines()
    nombres = {}
    eventos = []
    for linea in origen:
        evento = re.fullmatch(r"evento n=(\d+) ns=(\d+) remitente=\S+ ruta=(\S+)", linea)
        if evento and evento[3].startswith(APP):
            eventos.append((int(evento[1]), int(evento[2]), evento[3]))
        objeto = re.fullmatch(r"objeto n=(\d+) rol=(\S+) nombre=(.*)", linea)
        if objeto and objeto[2] in {"button", "text_box"}:
            nombres[int(objeto[1])] = "texto" if objeto[2] == "text_box" else objeto[3].strip("'\"")
    por_ruta = {}
    for numero, _, ruta in eventos:
        if numero in nombres:
            conocido = por_ruta.setdefault(ruta, nombres[numero])
            if conocido != nombres[numero]:
                raise ValueError("una misma ruta cambió de identidad")
    return [
        Evento(numero, ns, ruta, nombres.get(numero, por_ruta.get(ruta)))
        for numero, ns, ruta in eventos
    ]


def leer_causas(prefijo):
    motor, perdidas = None, None
    marcas = {}
    objetos = {}
    for linea in Path(prefijo + ".interno").read_text().splitlines():
        if linea.startswith("motor_voz: nombre="):
            motor = linea.partition("=")[2]
        elif linea.startswith("marcas_perdidas: cantidad="):
            perdidas = int(linea.partition("=")[2])
        elif linea.startswith("dicho: "):
            encabezado, _, frase = linea.partition(" frase=")
            nombre = FRASES.get(frase.strip('"'))
            if nombre:
                objetos.setdefault(int(encabezado.partition("=")[2]), nombre)
        marca = re.fullmatch(r"marca: etapa=([18]) nombre=\S+ causa=(\d+) nanos=(\d+)", linea)
        if marca:
            etapa, causa, ns = map(int, marca.groups())
            clave = causa, etapa
            if clave in marcas:
                raise ValueError(f"marca repetida: causa {causa}, etapa {etapa}")
            marcas[clave] = ns
    if motor not in {"daniela", "espeak"} or perdidas != 0:
        raise ValueError("motor efectivo o cierre sin marcas perdidas sin confirmar")
    causas = [
        Causa(causa, marcas[(causa, 1)], objeto, marcas.get((causa, 8)))
        for causa, objeto in objetos.items()
        if (causa, 1) in marcas
    ]
    return motor, sorted(causas, key=lambda causa: causa.ns), len(objetos) - len(causas)


def pares_cercanos(eventos, causas, base):
    pares = []
    anterior = -1
    for indice, evento in enumerate(eventos):
        for candidato in range(anterior + 1, len(causas)):
            causa = causas[candidato]
            diferencia = evento.ns - causa.ns - base
            if diferencia < -RESIDUO_MAX_RELOJES_MS * NS_MS:
                break
            if abs(diferencia) <= RESIDUO_MAX_RELOJES_MS * NS_MS and evento.objeto == causa.objeto:
                pares.append((indice, candidato))
                anterior = candidato
                break
    return tuple(pares)


def anclar(eventos, causas, inicio_pcm):
    # The recorder starts before the reader and the application opens after the reader.
    base_minima = inicio_pcm - RESIDUO_MAX_RELOJES_MS * NS_MS
    bases = {
        evento.ns - causa.ns
        for evento in eventos
        for causa in causas
        if evento.objeto == causa.objeto and base_minima <= evento.ns - causa.ns <= eventos[0].ns
    }
    candidatos = {pares_cercanos(eventos, causas, base) for base in bases}
    mejor = max(map(len, candidatos), default=0)
    maximos = [pares for pares in candidatos if len(pares) == mejor]
    if mejor < 3 or len(maximos) != 1:
        raise ValueError(f"anclaje ambiguo o insuficiente: {len(maximos)} soluciones de {mejor} pares")
    pares = maximos[0]
    bases_pares = [eventos[e].ns - causas[c].ns for e, c in pares]
    base = int(median(bases_pares))
    residuo = max(abs(valor - base) for valor in bases_pares)
    if residuo > RESIDUO_MAX_RELOJES_MS * NS_MS:
        raise ValueError(f"residuo de relojes {residuo / NS_MS:.3f} ms fuera de tolerancia")
    return dict(pares), base, residuo


def leer_tramos(prefijo):
    patron = r"tramo ns_inicio=(\d+) ns_fin=(\d+)"
    texto = Path(prefijo + ".tramos").read_text()
    return sorted((int(inicio), int(fin)) for inicio, fin in re.findall(patron, texto))


def tramos_pcm(prefijo, inicio):
    datos = Path(prefijo + ".pcm").read_bytes()
    if len(datos) % 8:
        raise ValueError("PCM estéreo truncado")
    muestras = array("f")
    muestras.frombytes(datos)
    if sys.byteorder != "little":
        muestras.byteswap()
    tramos, primero, ultimo = [], None, None
    for indice, (izq, der) in enumerate(zip(muestras[::2], muestras[1::2])):
        if izq != 0.0 or der != 0.0:
            if primero is None:
                primero = indice
            ultimo = indice
        elif primero is not None and indice - ultimo >= 48:
            tramos.append((primero, ultimo + 1))
            primero = None
    if primero is not None:
        tramos.append((primero, ultimo + 1))
    return [
        (inicio + a * 1_000_000_000 // FRECUENCIA, inicio + b * 1_000_000_000 // FRECUENCIA)
        for a, b in tramos
    ]


def calibrar_pcm(tramos, pcm):
    informe = {"tramos": len(tramos), "tramos_pcm": len(pcm), "escala_global": False}
    if len(tramos) != len(pcm) or not tramos:
        informe["escala_ordinal"] = False
        return {}, informe
    diferencias = [a - c for (a, _), (c, _) in zip(tramos, pcm)]
    errores = [abs((b - a) - (d - c)) for (a, b), (c, d) in zip(tramos, pcm)]
    calibraciones = {}
    for indice, (inicio, _) in enumerate(tramos):
        cambio = abs(diferencias[indice] - diferencias[max(0, indice - 1)])
        if cambio <= INCERTIDUMBRE_PCM_MS * NS_MS and errores[indice] <= INCERTIDUMBRE_PCM_MS * NS_MS:
            calibraciones[inicio] = diferencias[indice]
    informe.update({
        "escala_global": max(diferencias) - min(diferencias) <= INCERTIDUMBRE_PCM_MS * NS_MS,
        "escala_ordinal": True, "tramos_con_escala_local": len(calibraciones),
        "delta_min_ms": min(diferencias) / NS_MS, "delta_max_ms": max(diferencias) / NS_MS,
        "p95_error_duracion_ms": sorted(errores)[math.ceil(len(errores) * 0.95) - 1] / NS_MS,
    })
    return calibraciones, informe


def hay_senal(tramos, inicio, fin):
    return any(a < fin and b > inicio for a, b in tramos)


def muestra(evento, causa, fin, tramos, base):
    dato = {"evento": evento.n, "objeto": evento.objeto, "causa": None, "externa_ms": None}
    if causa is None or causa.cuadro is None:
        if evento.objeto is None:
            dato["estado"] = "sin_identidad"
        else:
            dato["estado"] = "sin_causa" if causa is None else "sin_marca_8"
        if causa is not None:
            dato["causa"] = causa.n
        return dato
    dato["causa"] = causa.n
    if causa.cuadro < causa.ns:
        dato["estado"] = "marca_8_antes_del_evento"
        return dato
    dato["interna_ms"] = (causa.cuadro - causa.ns) / NS_MS
    audible = next((inicio for inicio, _ in tramos if evento.ns <= inicio < fin), None)
    if audible is not None:
        dato["primer_tramo_ns"] = audible
        dato["primer_tramo_ms"] = (audible - evento.ns) / NS_MS
        dato["tramo_menos_callback_ms"] = (audible - causa.cuadro - base) / NS_MS
    if hay_senal(tramos, evento.ns - SILENCIO_PREVIO_MS * NS_MS, evento.ns):
        dato["estado"] = "audio_previo"
    elif audible is None:
        dato["estado"] = "sin_tramo_en_ventana"
    elif abs(audible - causa.cuadro - base) > MARGEN_CALLBACK_MS * NS_MS:
        dato["estado"] = "primer_tramo_fuera_del_margen"
    else:
        dato["estado"] = "valida"
        dato["externa_ms"] = dato["primer_tramo_ms"]
    return dato


def cotejar_pcm(dato, evento, pcm, escalas):
    calibre = escalas.get(dato.get("primer_tramo_ns"))
    dato["pcm_escala_local"] = calibre is not None
    if calibre is None:
        return
    ventana_pcm = evento.ns - calibre
    # We leave a 25 ms guard next to the event so as not to confuse new audio with previous audio.
    previo = hay_senal(pcm, ventana_pcm - SILENCIO_PREVIO_MS * NS_MS, ventana_pcm - INCERTIDUMBRE_PCM_MS * NS_MS)
    dato["pcm_delta_reloj_ms"] = calibre / NS_MS
    dato["pcm_senal_en_previa_con_guarda"] = previo
    if dato["estado"] == "valida" and previo:
        dato["estado"] = "pcm_discrepa"
        dato["externa_ms"] = None


def resumen(datos):
    valores = sorted(dato["externa_ms"] for dato in datos if dato["externa_ms"] is not None)
    informe = {
        "n": len(valores),
        "n_con_cotejo_pcm": sum(dato["estado"] == "valida" and dato["pcm_escala_local"] for dato in datos),
        "estados": Counter(dato["estado"] for dato in datos),
    }
    if valores:
        informe.update({f"p{p}_ms": valores[math.ceil(len(valores) * p / 100) - 1] for p in (50, 95, 99)})
    return informe


def informar(prefijo, cantidad=None):
    motor, causas, sin_marca_1 = leer_causas(prefijo)
    eventos = leer_eventos(prefijo)
    if not eventos:
        raise ValueError("faltan eventos de la aplicación de prueba")
    inicio_pcm = int(Path(prefijo + ".pcm.inicio").read_text())
    parejas, base, residuo = anclar(eventos, causas, inicio_pcm)
    tramos = leer_tramos(prefijo)
    pcm = tramos_pcm(prefijo, inicio_pcm)
    escalas, informe_pcm = calibrar_pcm(tramos, pcm)
    apertura = next((indice for indice, evento in enumerate(eventos) if evento.objeto == "Aceptar"), 0)
    limite = len(eventos) if cantidad is None else min(len(eventos), apertura + cantidad)
    datos = []
    for indice in range(apertura, limite):
        evento = eventos[indice]
        causa = causas[parejas[indice]] if indice in parejas else None
        fin = eventos[indice + 1].ns if indice + 1 < len(eventos) else evento.ns + 500 * NS_MS
        dato = muestra(evento, causa, fin, tramos, base)
        cotejar_pcm(dato, evento, pcm, escalas)
        datos.append(dato)
    return {
        "serie": Path(prefijo).name, "motor": motor, "pares": len(parejas),
        "criterio": {
            "medida": "evento AT-SPI a primer cuadro con señal en monitor de sumidero nulo",
            "silencio_previo_ms": SILENCIO_PREVIO_MS,
            "residuo_max_relojes_ms": RESIDUO_MAX_RELOJES_MS,
            "margen_al_callback_ms": MARGEN_CALLBACK_MS,
            "incertidumbre_pcm_local_ms": INCERTIDUMBRE_PCM_MS,
        },
        "residuo_max_relojes_ms": residuo / NS_MS,
        "origen_interno_menos_inicio_pcm_ms": (base - inicio_pcm) / NS_MS,
        "eventos_antes_del_primer_aceptar": apertura,
        "eventos_sin_identidad_antes_del_primer_aceptar": sum(e.objeto is None for e in eventos[:apertura]),
        "eventos_esperados": cantidad, "eventos_analizados": len(datos),
        "eventos_faltantes": None if cantidad is None else max(0, cantidad - len(datos)),
        "eventos_posteriores": len(eventos) - limite,
        "causas_sin_evento": len(causas) - len(parejas),
        "frases_sin_marca_1": sin_marca_1,
        "pcm": informe_pcm, "resumen": resumen(datos), "muestras": datos,
    }


def escribir_csv(reportes):
    campos = (
        "serie", "motor", "evento", "objeto", "causa", "estado", "externa_ms", "interna_ms",
        "primer_tramo_ms", "tramo_menos_callback_ms", "pcm_escala_local", "pcm_senal_en_previa_con_guarda",
    )
    escritor = csv.DictWriter(sys.stdout, campos, extrasaction="ignore", lineterminator="\n")
    escritor.writeheader()
    for reporte in reportes:
        serie = reporte["serie"]
        for muestra in reporte["muestras"]:
            escritor.writerow({"serie": serie, "motor": reporte["motor"], **muestra})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--eventos", type=int, help="máximo de eventos por serie a partir del primer Aceptar")
    parser.add_argument("--csv", action="store_true", help="escribe una fila por evento analizado")
    parser.add_argument("prefijos", nargs="+")
    args = parser.parse_args()
    if args.eventos is not None and args.eventos <= 0:
        parser.error("--eventos debe ser positivo")
    reportes = []
    try:
        for prefijo in args.prefijos:
            reportes.append(informar(prefijo, args.eventos))
    except (ValueError, OSError) as error:
        parser.error(f"{prefijo}: {error}")
    if args.csv:
        escribir_csv(reportes)
    else:
        print(json.dumps(reportes, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
