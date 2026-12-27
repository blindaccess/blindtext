"""Valida el experimento de prefijo cero exacto contra el PCM posterior al recorte."""
from __future__ import annotations

import csv
from fractions import Fraction
import io
from pathlib import Path

from estadistica_muestras import percentil_rango_cercano
from primer_pcm import entero

EVENTOS = (
    "antes_iniciar_ns", "despues_iniciar_ns", "entrada_trabajador_ns", "aceptada_ns",
    "antes_sintesis_ns", "despues_sintesis_ns", "primer_callback_ns", "antes_publicacion_ns",
    "publicacion_pcm_ns", "primer_pull_ns", "primera_aceptacion_ns", "primer_pcm_pipewire_ns",
    "primera_senal_pipewire_ns", "primera_senal_espeak_ns", "antes_aceptacion_ns",
)
CONTEOS = (
    "duplicadas", "errores_globales", "callbacks_espeak", "muestras_espeak",
    "primer_bloque_espeak", "primera_senal_espeak_indice", "callbacks_pipewire",
    "primera_senal_pipewire_indice", "sintetizadas", "aceptadas", "copiadas",
)
DIMENSIONES = (
    "pw_primer_buffer", "pw_buffer_min", "pw_buffer_max", "pw_buffer_primera_senal",
    "pw_indice_en_buffer_primera_senal",
)
CABECERA = ("secuencia",) + EVENTOS + CONTEOS + DIMENSIONES + ("recortadas_iniciales",)
CAMINO = (
    "antes_iniciar_ns", "entrada_trabajador_ns", "aceptada_ns", "antes_sintesis_ns",
    "primer_callback_ns", "antes_publicacion_ns", "primer_pull_ns", "antes_aceptacion_ns",
    "primer_pcm_pipewire_ns", "primera_senal_pipewire_ns",
)
# Marks taken after publishing do not delimit the instant of publication: another thread may consume
# before the producer records its return.
RELACIONES = tuple(zip(CAMINO, CAMINO[1:])) + (
    ("antes_iniciar_ns", "despues_iniciar_ns"),
    ("despues_iniciar_ns", "primer_pull_ns"),
    ("antes_publicacion_ns", "publicacion_pcm_ns"),
    ("antes_aceptacion_ns", "primera_aceptacion_ns"),
    ("primer_callback_ns", "primera_senal_espeak_ns"),
    ("primera_senal_espeak_ns", "despues_sintesis_ns"),
    ("primera_senal_espeak_ns", "primera_senal_pipewire_ns"),
    ("primera_senal_espeak_ns", "antes_publicacion_ns"),
)


def analizar(texto, registros):
    if len(texto.encode("utf-8")) > 262144 or len(registros) != 25:
        raise ValueError("traza excesiva o serie histórica incompleta")
    lector = csv.DictReader(io.StringIO(texto), strict=True)
    if tuple(lector.fieldnames or ()) != CABECERA:
        raise ValueError("cabecera de traza distinta")
    filas = []
    for campos in lector:
        if set(campos) != set(CABECERA) or len(filas) >= 25:
            raise ValueError("columnas o cantidad de traza inválidas")
        fila = {nombre: entero(campos[nombre]) for nombre in CABECERA}
        indice = len(filas)
        validar_fila(fila, registros[indice], indice + 1, filas[-1] if filas else None)
        filas.append(fila)
    if len(filas) != 25:
        raise ValueError("se requieren 25 causas de traza completas")
    return tuple(filas)


def validar_fila(fila, registro, esperada, anterior):
    if fila["secuencia"] != esperada or registro.secuencia != esperada:
        raise ValueError("ID de traza duplicado, ausente o desordenado")
    if fila["duplicadas"] or fila["errores_globales"]:
        raise ValueError("traza con duplicadas o errores")
    if any(not registro.inicio_ns <= fila[e] <= registro.inicio_ns + 15_000_000_000 for e in EVENTOS):
        raise ValueError("evento fuera del reloj o plazo de su causa")
    if any(fila[a] > fila[b] for a, b in RELACIONES):
        raise ValueError("relación causal de traza invertida")
    if fila["primera_senal_pipewire_ns"] > registro.primer_pcm_ns:
        raise ValueError("observación de señal posterior al extremo histórico")
    if anterior and min(fila[e] for e in EVENTOS) < max(anterior[e] for e in EVENTOS):
        raise ValueError("causas de traza superpuestas")
    validar_conteos(fila, registro)
    validar_dimensiones(fila)


def validar_conteos(fila, registro):
    if not fila["callbacks_espeak"] or not fila["callbacks_pipewire"]:
        raise ValueError("faltan callbacks de la causa")
    total = fila["sintetizadas"]
    if not total or any(fila[k] != total for k in ("aceptadas", "copiadas")):
        raise ValueError("PCM de traza incompleto")
    if fila["muestras_espeak"] != fila["recortadas_iniciales"] + total:
        raise ValueError("total eSpeak distinto de recortadas más PCM conservado")
    if any(getattr(registro, k) != total for k in ("sintetizadas", "aceptadas", "copiadas")):
        raise ValueError("PCM de traza distinto del CSV histórico")
    if not 0 < fila["primer_bloque_espeak"] <= fila["muestras_espeak"]:
        raise ValueError("longitud del primer bloque eSpeak inválida")
    indice = fila["primera_senal_espeak_indice"]
    if indice != fila["recortadas_iniciales"] + fila["primera_senal_pipewire_indice"]:
        raise ValueError("desplazamiento de señal incoherente con el recorte")
    if not indice < fila["muestras_espeak"] or fila["primera_senal_pipewire_indice"] != 0:
        raise ValueError("índice global de señal distinto o fuera del PCM")


def validar_dimensiones(fila):
    minimo, maximo = fila["pw_buffer_min"], fila["pw_buffer_max"]
    if not 0 < minimo <= maximo <= 4096:
        raise ValueError("longitudes observadas del stream fuera de su capacidad")
    for campo in ("pw_primer_buffer", "pw_buffer_primera_senal"):
        if not minimo <= fila[campo] <= maximo:
            raise ValueError("longitud del callback fuera de los extremos observados")
    local = fila["pw_indice_en_buffer_primera_senal"]
    if not local < fila["pw_buffer_primera_senal"]:
        raise ValueError("índice local de señal fuera del callback")
    if local > fila["primera_senal_pipewire_indice"]:
        raise ValueError("índice local mayor que el global de señal")
    if fila["copiadas"] > fila["callbacks_pipewire"] * maximo:
        raise ValueError("callbacks insuficientes para el PCM copiado")


def fraccion(valor):
    return {"numerador": valor.numerator, "denominador": valor.denominator}


def metricas(fila, registro):
    ns = {f"{a.removesuffix('_ns')}__{b.removesuffix('_ns')}": fila[b] - fila[a]
          for a, b in zip(CAMINO, CAMINO[1:])}
    total = fila[CAMINO[-1]] - fila[CAMINO[0]]
    if sum(ns.values()) != total:
        raise ValueError("descomposición de tiempos inconsistente")
    ns["total_camino"] = total
    for nombre, a, b in (
        ("iniciar", "antes_iniciar_ns", "despues_iniciar_ns"),
        ("sintesis_completa", "antes_sintesis_ns", "despues_sintesis_ns"),
        ("bracket_publicacion", "antes_publicacion_ns", "publicacion_pcm_ns"),
        ("bracket_aceptacion", "antes_aceptacion_ns", "primera_aceptacion_ns"),
        ("primer_pcm_a_senal", "primer_pcm_pipewire_ns", "primera_senal_pipewire_ns"),
    ):
        ns[nombre] = fila[b] - fila[a]
    ns["retardo_observacion_historica"] = registro.primer_pcm_ns - fila[CAMINO[-1]]
    ns["previo_antes_iniciar"] = fila[CAMINO[0]] - registro.inicio_ns
    ns["total_historico"] = registro.delta_ns
    if ns["previo_antes_iniciar"] + total + ns["retardo_observacion_historica"] != registro.delta_ns:
        raise ValueError("extremos de traza no reconstruyen el delta histórico")
    indice = fila["primera_senal_espeak_indice"]
    return {
        "secuencia": registro.secuencia, "fase": registro.fase, "ns": ns,
        "ceros_iniciales_frames": indice,
        "recortadas_iniciales_frames": fila["recortadas_iniciales"],
        "recortadas_iniciales_ns_exactos": fraccion(Fraction(
            fila["recortadas_iniciales"] * 10**9, registro.frecuencia_hz)),
        "ceros_pcm_conservado_frames": fila["primera_senal_pipewire_indice"],
        "ceros_iniciales_ns_exactos": fraccion(Fraction(indice * 10**9, registro.frecuencia_hz)),
        "offset_en_callback_ns_exactos": fraccion(Fraction(
            fila["pw_indice_en_buffer_primera_senal"] * 10**9, registro.frecuencia_hz)),
        "stream_frames_observados": {k: fila[k] for k in DIMENSIONES},
        "stream_duraciones_ns_exactas": {k: fraccion(Fraction(fila[k] * 10**9, registro.frecuencia_hz))
                                         for k in DIMENSIONES[:-1]},
    }


def estadisticas(valores):
    return {
        "muestras": len(valores), "minimo_ns": min(valores), "maximo_ns": max(valores),
        **{f"p{p}_ns": percentil_rango_cercano(valores, p) for p in (50, 95, 99)},
    }


def resumir(filas, registros):
    detalles = [metricas(f, r) for f, r in zip(filas, registros)]
    grupos = {}
    for fase in ("inicial", "calentamiento", "medicion"):
        grupo = [d for d in detalles if d["fase"] == fase]
        grupos[fase] = {nombre: estadisticas([d["ns"][nombre] for d in grupo])
                        for nombre in grupo[0]["ns"]}
    return {
        "traza_validada": True, "causas": len(filas), "grupos": grupos, "causas_detalle": detalles,
        "limite": "Observación en callback antes de queue_buffer; sin latencia física del dispositivo.",
        "camino": list(CAMINO),
        "interpretacion": [
            "Tramos del camino contiguos y no negativos; su suma coincide con total_camino por causa.",
            "AntesAceptacion es el primer intento de escritura, que puede aceptar cero frames.",
            "DespuesIniciar puede seguir al worker; PublicacionPcm puede seguir al pull.",
            "PrimeraAceptacion es posterior a escribir y puede seguir al consumo en PipeWire.",
            "Brackets y síntesis completa se superponen al camino: no sumarlos a sus tramos.",
            "Índice eSpeak/rate mide el prefijo retirado; índice PW=0 en el PCM conservado.",
            "Dimensiones del stream a frecuencia_hz del CSV; no acreditan el quantum del grafo.",
        ],
    }


def leer(ruta: Path, registros):
    with ruta.open("rb") as archivo:
        datos = archivo.read(262145)
    if len(datos) > 262144:
        raise ValueError("archivo de traza excesivo")
    return resumir(analizar(datos.decode("utf-8"), registros), registros)
