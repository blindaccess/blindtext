#!/usr/bin/env python3
"""Analiza series de la medición externa de un lector contra el monitor del sumidero nulo.

uso: scripts/analyze-external-measurement.py [--escenario foco|eco|corte|flecha|tab] [--maximo N]
        [--calibracion-ms MS] [--interno-blindtext ETIQUETA] [--correlacion ETIQUETA=VOZ[:MS]] [--json]
        ETIQUETA=PREFIJO[,PREFIJO...] [ETIQUETA=PREFIJO,...]

Con `--correlacion ETIQUETA=VOZ[:PLANTILLA_MS]` (repetible) esa etiqueta se mide por correlación
cruzada normalizada con el audio crudo (`PREFIJO.pcm`, que deja el grabador con `--crudo`): se
sintetiza con espeak-ng el texto que el lector debería decir —la letra tecleada en eco, la fila
nueva en flecha— con esa voz de espeak-ng y se busca su posición en la ventana posterior a la
tecla. Así se ve el arranque de la frase nueva aunque no haya silencio antes. La plantilla se
recorta a los primeros milisegundos (45 en eco, 400 en flecha, o los que pida PLANTILLA_MS): la
frase entera no entra en la ventana de búsqueda y las colas de la voz se apartan entre lectores.

Cada PREFIJO es el de una serie (los archivos que deja scripts/measure-external-focus.sh). Según el
escenario cambia el evento y el extremo:

- foco: evento `object:state-changed:focused` de la aplicación de prueba (se descartan los dos
  primeros de cada serie, que son la apertura de la ventana) a primer cuadro con señal.
- eco: tecla de la aplicación de prueba (`PREFIJO.teclas`) al arranque del primer tramo con señal
  posterior: una porción de audio separada de la anterior por al menos 1 ms de silencio. A 12
  caracteres por segundo la letra anterior (0,54 s con espeak) se corta y no queda silencio, así
  que las series se corren a 1,5 por segundo para que el arranque sea observable.
- flecha: tecla de la aplicación de prueba al arranque del tramo de la fila nueva, con la misma
  regla que el eco, o por correlación con `--correlacion` (la voz nueva de blindtext arranca pegada
  al corte de la anterior y no deja silencio). La plantilla es la frase que el lector anunció según
  su bitácora (`dicho`): la primera flecha después de enfocar la lista anuncia el ancestro («lista.
  Elemento …») y su audio empieza con esa palabra, así que sintetizar solo la fila la ubicaría unos
  cientos de milisegundos tarde. Para la etiqueta que pide `--interno-blindtext` las latencias
  salen de las marcas internas del lector (`PREFIJO.interno`).
- corte: tecla de la aplicación de prueba al final de la voz vieja: el tramo que contiene la tecla.
  Se descarta la tecla cuando la voz sigue sonando hasta el cambio de foco (la tecla no cortó) o
  cuando lo que termina es solo una pausa entre palabras.

La hora audible de un cuadro es la de blindtext (`cuadro.rs`): hora del ciclo del monitor más el
lugar del cuadro dentro del ciclo (`T + J/48000`). Se descarta, y se cuenta aparte, el evento que
llega con audio en curso (algún ciclo con señal en los 40 ms anteriores). Los percentiles usan el
rango más cercano, igual que `banco_latencia`.

Para los escenarios `foco`, `eco` y `corte` compara además con las marcas internas de las series de
blindtext (`.interno`): estima el desfase entre los relojes votando sobre pares de eventos y, por
cada evento emparejado, informa la diferencia entre la latencia externa y la interna. En el
escenario de foco esa diferencia resultó constante en un ciclo de audio (21,35 ms); con las teclas
mandadas por el teclado virtual, la hora de la tecla es la del emisor y la diferencia bajó a 1,2 ms
en eco y 7,7 ms en corte. `--calibracion-ms` fija la calibración a mano (por omisión, la del
escenario de foco) y las cifras corregidas la restan a todos los sujetos; para comparar lectores,
las cifras crudas son las de la misma herramienta. `--json` escribe un objeto con los agregados por
etiqueta, para `gate-milestone1.py`.
"""
from __future__ import annotations

import json
import math
import re
import sys
from collections import defaultdict
from pathlib import Path

FREQUENCY = 48000
CYCLE_NS = 1024 * 1_000_000_000 // FREQUENCY
WINDOW_PREVIOUS_NS = 40_000_000
WINDOW_CUTOFF_NS = 600_000_000
# Minimum pause before the next phrase to consider a voice cut: between two phrases the natural
# pause is tens of milliseconds; a cut leaves the rest of the cycle silent.
SILENCE_CUTOFF_NS = 100_000_000
SILENCE_NS = 8_000_000
PATH_APP = "/ar/blindtext/PruebaGtk4/"
DISCARDED_TO_THE_START = 2
SYMBOLS = {
    "eco": set(range(0x61, 0x7B)),
    # The key that cuts the voice in the cut scenario: Ctrl (0xFFE3), Escape (0xFF1B) or the letter
    # "a" (0x61), the only one that also silences Orca.
    "corte": {0xFFE3, 0xFF1B, 0x61},
    "flecha": {0xFF54},
    "tab": {0xFF09},
}
STAGES_INTERNAL = {
    "foco": ("evento_recibido", "primer_cuadro_audible"),
    "eco": ("tecla_llegada", "primer_cuadro_audible_eco"),
    "corte": ("tecla_llegada", "primer_cuadro_tras_corte"),
}


def range_extent(sequence_set, p):
    s = sorted(sequence_set)
    r = max(1, -(-p * len(s) // 100))
    return s[r - 1]


def line_summary(object_name, data_ns):
    if not data_ns:
        return f"{object_name}: sin datos"
    ms = [x / 1e6 for x in data_ns]
    return (f"{object_name}: n={len(ms)} p50 {range_extent(ms, 50):.2f} p95 {range_extent(ms, 95):.2f} "
            f"p99 {range_extent(ms, 99):.2f} max {max(ms):.2f} min {min(ms):.2f} (ms)")


def read_events(file_path):
    events, objects = [], {}
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("evento "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            events.append({"n": int(c["n"]), "ns": int(c["ns"]), "ruta": c["ruta"]})
        elif text_line.startswith("objeto "):
            m = re.match(r"objeto n=(\d+) rol=(\S+) nombre=(.*)$", text_line)
            objects[int(m.group(1))] = (m.group(2), m.group(3).strip("'\""))
    for e in events:
        role, object_name = objects.get(e["n"], ("?", "?"))
        e["objeto"] = object_name if role == "button" else ("entrada" if role == "text_box" else role)
    return events


def read_keys(file_path, scenario):
    """las teclas del escenario, sin las de activación de la ventana (Escape, Alt y Tab).

    El teclado anota `tecleo: inicio` o `orden` cuando arranca el guion que mide: todo lo anterior
    es la activación de la ventana y no cuenta. Además se filtra por el símbolo del escenario.
    """
    symbols = SYMBOLS.get(scenario)
    line_count = open(file_path, encoding="utf-8").read().splitlines()
    # Without a marker (old series) all the keys of the scenario's symbol are taken.
    there_is_marker = any(l.startswith("tecleo: inicio") or l.startswith("orden ") for l in line_count)
    starts = not there_is_marker
    keycaps = []
    for text_line in line_count:
        if text_line == "escenario: fin":
            break
        if text_line.startswith("tecleo: inicio") or text_line.startswith("orden "):
            starts = True
            continue
        if not starts or not text_line.startswith("tecla "):
            continue
        c = dict(re.findall(r"(\w+)=(\S+)", text_line))
        if symbols is not None and int(c["simbolo"]) not in symbols:
            continue
        keycaps.append({"n": int(c["n"]), "ns": int(c["ns"]), "simbolo": int(c["simbolo"])})
    return keycaps


def read_segments(file_path):
    """los tramos con señal que dejó el grabador: [(hora de inicio, hora de fin)]."""
    spans = []
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("tramo "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            # An end that the recorder did not confirm never comes.
            end = math.inf if c.get("incompleto") == "1" else int(c["ns_fin"])
            spans.append((int(c["ns_inicio"]), end))
    return spans


def next_times(items, everything):
    """La hora de lo que sigue a cada uno: hasta ahí, lo que suena es su respuesta y de nadie más."""
    times = sorted(entry["ns"] for entry in everything)
    return [next((ns for ns in times if ns > entry["ns"]), None) for entry in items]


def measure_segments(keycaps, spans, everything=None):
    """Para cada tecla: (tecla, hora del arranque del primer tramo posterior o None, False).

    Un tramo es una porción con señal separada de la anterior por al menos 5 ms de silencio, así que
    su arranque es el comienzo audible de la frase nueva aunque la anterior se haya cortado en el
    medio de un ciclo. El «audio previo» no descarta nada: el arranque buscado es posterior a la tecla.
    """
    results = []
    for key_button, following in zip(keycaps, next_times(keycaps, everything or keycaps)):
        t = key_button["ns"]
        startup_layer = next((startup_state for startup_state, _ in spans if startup_state >= t), None)
        if startup_layer is not None and following is not None and startup_layer >= following:
            startup_layer = None
        results.append((key_button, startup_layer, False))
    return results


def read_blocks(file_path):
    blocks, summary = [], ""
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("bloque "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            ns, first_entry, last_item = int(c["ns"]), int(c["primera"]), int(c["ultima"])
            blocks.append((ns, ns + first_entry * 1_000_000_000 // FREQUENCY, ns + last_item * 1_000_000_000 // FREQUENCY))
        elif text_line.startswith("resumen "):
            summary = text_line.strip()
    return blocks, summary


def measure_first(events, blocks, everything=None):
    """Para cada evento: (evento, hora del primer cuadro con señal o None, con_audio_previo)."""
    results = []
    startup_state = 0
    for e, following in zip(events, next_times(events, everything or events)):
        t = e["ns"]
        prior_state = any(t - WINDOW_PREVIOUS_NS <= b[0] <= t for b in blocks)
        audible = None
        while startup_state < len(blocks) and blocks[startup_state][1] < t - CYCLE_NS:
            startup_state += 1
        for b in blocks[startup_state:]:
            if b[1] >= t:
                audible = b[1] if following is None or b[1] < following else None
                break
        results.append((e, audible, prior_state))
    return results


def measure_cutoff(keycaps, blocks, focuses):
    """Para cada tecla: (tecla, hora de la última muestra de la voz vieja o None, con_audio_previo).

    La voz vieja es la frase que sonaba al llegar la tecla; la frase siguiente empieza con el
    cambio de foco. Si entre la última muestra audible y ese cambio de foco queda una pausa de al
    menos SILENCIO_CORTE_NS, la voz se cortó ahí; si el audio sigue hasta la frase siguiente, la
    tecla no la cortó y la tecla se descarta. Las pausas entre palabras no cuentan: siempre vuelve
    a sonar antes del cambio de foco.
    """
    results = []
    for key_button in keycaps:
        t = key_button["ns"]
        prior_state = any(t - WINDOW_PREVIOUS_NS <= b[0] <= t for b in blocks)
        following_items = [navigation_target for navigation_target in focuses if navigation_target > t]
        end_phrase = min(following_items) if following_items else t + WINDOW_CUTOFF_NS
        within = [b for b in blocks if t <= b[1] < end_phrase]
        end_point = None
        if within and end_phrase - within[-1][2] >= SILENCE_CUTOFF_NS:
            end_point = within[-1][2]
        results.append((key_button, end_point, prior_state))
    return results


def measure_cutoff_segments(keycaps, spans, blocks, focuses):
    """Para cada tecla: (tecla, hora de la última muestra de la voz vieja o None, con_audio_previo).

    La voz vieja termina en el tramo que contiene la tecla: la tecla la corta ahí y lo que venga
    después es la frase siguiente o el eco de la propia tecla. Se descarta cuando el audio sigue
    sonando hasta el cambio de foco (la tecla no cortó) y cuando la pausa es solo entre palabras:
    en los dos casos la última muestra antes del cambio de foco queda pegada a él.
    """
    results = []
    for key_button in keycaps:
        t = key_button["ns"]
        prior_state = any(t - WINDOW_PREVIOUS_NS <= b[0] <= t for b in blocks)
        following_items = [navigation_target for navigation_target in focuses if navigation_target > t]
        end_phrase = min(following_items) if following_items else t + WINDOW_CUTOFF_NS
        within = [range_segment for range_segment in spans if range_segment[0] <= t <= range_segment[1]]
        # A sound that is still there just before the focus was not cut, wherever its span ends.
        goes_on = any(first < end_phrase and last > max(t, end_phrase - SILENCE_CUTOFF_NS)
                      for first, last in spans)
        later_items = [range_segment for range_segment in spans if t <= range_segment[1] < end_phrase]
        end_point = None
        if within and later_items and not goes_on:
            end_point = within[0][1]
            if end_point <= t:
                end_point = None
        results.append((key_button, end_point, prior_state))
    return results


def arrow_internal(name_prefix, greatest: int | None = None):
    """(latencias, teclas sin audio). Mide de la tecla al primer cuadro audible de la fila.

    Usa las marcas internas del lector. Sirve para blindtext en el escenario de flecha: su voz
    nueva arranca pegada al corte de la anterior, sin silencio, así que el observador externo no
    puede ver el arranque. Cada tecla que
    el hilo de entrada marca (tecla_llegada) se empareja con el cambio de foco que le sigue y su
    primer cuadro audible.
    """
    marks = defaultdict(dict)
    for text_line in open(f"{name_prefix}.interno", encoding="utf-8"):
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    keycaps = sorted(v["tecla_llegada"] for v in marks.values() if "tecla_llegada" in v)
    focuses = sorted((v["evento_recibido"], cause) for cause, v in marks.items() if "evento_recibido" in v)
    latencies = []
    # The next key of the whole series ends the answer of each one, so no focus serves two.
    limits = [*keycaps[1:], None]
    keycaps = keycaps[:greatest]
    for key_button, limit in zip(keycaps, limits):
        following_items = [(navigation_target, cause) for navigation_target, cause in focuses if navigation_target > key_button]
        if not following_items or (limit is not None and following_items[0][0] >= limit):
            continue
        _, cause = following_items[0]
        audio = marks[cause].get("primer_cuadro_audible")
        if audio is not None and audio >= key_button:
            latencies.append(audio - key_button)
    return latencies, len(keycaps) - len(latencies)


def phrases_per_arrow(file_path):
    """la frase que blindtext anunció en cada flecha, en el orden de las teclas.

    Empareja cada tecla con la primera causa que se crea después (el mismo criterio de
    [`leer_interno_flecha`]) y toma la frase de la bitácora (`dicho`). La frase es lo que arranca
    después de la tecla: la primera flecha después de enfocar la lista anuncia el ancestro
    («lista. Elemento …»), no solo la fila, y su audio empieza con esa palabra.
    """
    marks = defaultdict(dict)
    phrases = {}
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
        elif text_line.startswith("dicho: "):
            m = re.match(r'dicho: causa=(\d+) frase="(.*)"\s*$', text_line)
            if m:
                phrases[int(m.group(1))] = m.group(2)
    events = sorted(
        (v["evento_recibido"], cause) for cause, v in marks.items() if "evento_recibido" in v
    )
    keycaps = sorted({v["tecla_llegada"] for v in marks.values() if "tecla_llegada" in v})
    stated_values = []
    for key_button in keycaps:
        following_items = [(input_event, cause) for input_event, cause in events if input_event > key_button]
        phrase = phrases.get(following_items[0][1]) if following_items else None
        # Only the arrows, in order: the internal one also notes the session keys, which do not
        # announce a row.
        if phrase and "Elemento " in phrase:
            stated_values.append(phrase)
    return stated_values


def measure_correlation(keycaps, pcm, scenario, setting, everything: list | None = None):
    """Para cada tecla: (tecla, hora del arranque de la frase nueva por correlación, False).

    Sintetiza el texto esperado con la voz del lector y busca su posición en el audio crudo del
    sumidero con correlación cruzada normalizada. Encuentra el arranque aunque no haya silencio
    antes: la plantilla es la forma de onda de la frase, no un umbral de energía. `ajuste` trae la
    voz de espeak-ng y, si están, los milisegundos de plantilla y las frases que dijo el lector.
    """
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start

    voice, phrases = setting["voz"], setting.get("frases")
    startup_state = time_start(pcm, None)
    event_signal = read_raw(pcm, FREQUENCY_GRAPH)
    # The typing rhythm decides how long the audible letter lasts: at 12 per second the previous one
    # is cut at 83 ms, so the template and the search have to fit in that gap.
    everything = everything or keycaps
    intervals = [b["ns"] - a["ns"] for a, b in zip(everything, everything[1:])]
    step = sorted(intervals)[len(intervals) // 2] if intervals else 0
    results = []
    following_times = next_times(keycaps, everything)
    for number, (key_button, following) in enumerate(zip(keycaps, following_times), start=1):
        t = key_button["ns"]
        if scenario == "eco":
            # The typed letter is noted: if the composer loses one, the count is not shifted.
            symbol = key_button.get("simbolo", ord("a") + (number - 1) % 26)
            phrase = chr(symbol) if 0x61 <= symbol <= 0x7A else "a"
            if 0 < step < 200_000_000:
                template_ms, pane = 45, int(step * 9 // 10)
            else:
                template_ms, pane = 200, 300_000_000
            threshold = 0.4
        else:
            # The spoken phrase goes in order with the arrows; if the count does not match, the row.
            stated_value = phrases[number - 1] if phrases else None
            phrase = stated_value or f"Elemento {number + 1} de la lista de prueba, elemento de lista"
            template_ms, pane, threshold = 400, 1_600_000_000, 0.4
        if setting.get("plantilla_ms"):
            template_ms = setting["plantilla_ms"]
        template = synthesize(phrase, "espeak-ng", FREQUENCY_GRAPH, template_ms, voice)
        desde = max(0, round((t - startup_state) * FREQUENCY_GRAPH / 1_000_000_000))
        hasta = min(len(event_signal), round((t + pane - startup_state) * FREQUENCY_GRAPH / 1_000_000_000))
        if following is not None:
            # An answer starts before the next key, also when that key is out of the series.
            starts = round((following - startup_state) * FREQUENCY_GRAPH / 1_000_000_000) - desde
            hasta = min(hasta, desde + starts + template.size - 1)
        if template.size == 0 or hasta - desde < template.size:
            results.append((key_button, None, False))
            continue
        input_values = correlation(template, event_signal[desde:hasta])
        if input_values.size == 0:
            results.append((key_button, None, False))
            continue
        # The start is the best alignment: the first position that passes the threshold is moved
        # forward a few milliseconds to the best fit (tested against blindtext's internal marks).
        item_position = int(input_values.argmax())
        if float(input_values[item_position]) < threshold:
            results.append((key_button, None, False))
            continue
        startup_layer = startup_state + round((desde + item_position) * 1_000_000_000 / FREQUENCY_GRAPH)
        results.append((key_button, startup_layer, False))
    return results


def read_internal(file_path, stages):
    """las causas de blindtext con las dos marcas pedidas: {causa: (hora de la primera, hora del fin)}."""
    marks = defaultdict(dict)
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    startup_state, end_point = stages
    return {k: (v[startup_state], v[end_point]) for k, v in marks.items() if startup_state in v and end_point in v}


def read_internal_arrow(file_path):
    """las flechas de blindtext: {n: (hora de la tecla, hora del arranque de la fila nueva)}.

    La marca `tecla_llegada` de cada flecha queda en la causa del objeto que tenía el foco, y la
    causa siguiente es la fila nueva: su `primer_cuadro_audible` es el arranque que se mide. Las
    causas viejas también llevan una marca de tecla (la que las cortó), así que se empareja por la
    primera causa que se crea después de la tecla, no por la causa de la marca.
    """
    marks = defaultdict(dict)
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    events = sorted(
        (v["evento_recibido"], cause) for cause, v in marks.items() if "evento_recibido" in v
    )
    keycaps = sorted({v["tecla_llegada"] for v in marks.values() if "tecla_llegada" in v})
    pairs = {}
    for number, key_button in enumerate(keycaps):
        following_items = [(input_event, cause) for input_event, cause in events if input_event > key_button]
        if not following_items:
            continue
        audio = marks[following_items[0][1]].get("primer_cuadro_audible")
        if audio is not None and audio >= key_button:
            pairs[number] = (key_button, audio)
    return pairs


def internal_of_scenario(file_path, scenario):
    """las causas internas emparejables con el evento externo del escenario, si las hay."""
    if scenario == "flecha":
        return read_internal_arrow(file_path)
    stages = STAGES_INTERNAL.get(scenario)
    return read_internal(file_path, stages) if stages else None


def estimate_offset(external_items, inner):
    """Desfase `externo - interno` por votación en cubos de 2 ms; devuelve (desfase, votos)."""
    votes = defaultdict(list)
    for e in external_items:
        for i in inner:
            d = e - i
            votes[d // 2_000_000].append(d)
    cube = max(votes, key=lambda k: len(votes[k]))
    candidates = sorted(votes[cube])
    return candidates[len(candidates) // 2], len(candidates)


def compare_with_internal(quantified, internal, audio_previous_expected=False):
    """Empareja eventos externos con causas internas; devuelve las diferencias de latencia y de instante."""
    if not quantified or not internal:
        return None
    time_difference, votes = estimate_offset([e["ns"] for e, _, _ in quantified], [i[0] for i in internal.values()])
    per_time = sorted(internal.values())
    dif_event, dif_latency = [], []
    for e, audible, prior_state in quantified:
        if audible is None or prior_state != audio_previous_expected:
            continue
        internal_key, internal_end = min(per_time, key=lambda couple: abs(couple[0] + time_difference - e["ns"]))
        if abs(internal_key + time_difference - e["ns"]) > 10_000_000:
            continue
        dif_event.append(e["ns"] - (internal_key + time_difference))
        dif_latency.append((audible - e["ns"]) - (internal_end - internal_key))
    return time_difference, votes, dif_event, dif_latency


def analyze_one_series(name_prefix, scenario, greatest, setting=None):
    blocks, summary = read_blocks(f"{name_prefix}.bloques")
    internal_path = Path(f"{name_prefix}.interno")
    if scenario == "foco":
        events = read_events(f"{name_prefix}.eventos")
        everyone = [e for e in events if e["ruta"].startswith(PATH_APP)]
        quantified = measure_first(everyone[DISCARDED_TO_THE_START:][:greatest], blocks, everyone)
        objects = everyone[DISCARDED_TO_THE_START:][:greatest]
        comparison = None
        if internal_path.exists():
            comparison = compare_with_internal(measure_first(events, blocks),
                                               read_internal(str(internal_path), STAGES_INTERNAL["foco"]))
        return quantified, objects, summary, len(events), comparison
    every_key = read_keys(f"{name_prefix}.teclas", scenario)
    keycaps = every_key[:greatest]
    segments_path = Path(f"{name_prefix}.tramos")
    pcm_path = Path(f"{name_prefix}.pcm")
    if scenario == "corte":
        focuses = sorted(e["ns"] for e in read_events(f"{name_prefix}.eventos") if e["ruta"].startswith(PATH_APP))
        if segments_path.exists():
            quantified = measure_cutoff_segments(keycaps, read_segments(str(segments_path)), blocks, focuses)
        else:
            quantified = measure_cutoff(keycaps, blocks, focuses)
    elif scenario in ("eco", "flecha") and setting and pcm_path.exists():
        # On an arrow the template is the phrase the reader announced, if the journal has it: the
        # first arrow says the ancestor before the row, and measuring only the row delays it.
        phrases = None
        if scenario == "flecha" and internal_path.exists():
            stated_values = phrases_per_arrow(str(internal_path))
            # The first causes of the session also name rows: the arrows are the last ones.
            enough = len(stated_values) >= len(every_key)
            aligned = stated_values[-len(every_key):] if enough else None
            phrases = aligned[:len(keycaps)] if aligned else None
        expected = setting | {"frases": phrases}
        quantified = measure_correlation(keycaps, str(pcm_path), scenario, expected, every_key)
    elif scenario in ("eco", "flecha", "tab") and segments_path.exists():
        quantified = measure_segments(keycaps, read_segments(str(segments_path)), every_key)
    else:
        quantified = measure_first(keycaps, blocks, every_key)
    comparison = None
    internal = internal_of_scenario(str(internal_path), scenario) if internal_path.exists() else None
    if internal:
        comparison = compare_with_internal(quantified, internal,
                                           audio_previous_expected=scenario == "corte")
    return quantified, keycaps, summary, len(keycaps), comparison


def analyze_group(accessible_label, prefixes, scenario, greatest, print_output=True, setting=None):
    all_items, per_object = [], defaultdict(list)
    prior_items = without_audio = 0
    dif_lat, dif_ev = [], []
    if print_output:
        print(f"== {accessible_label}")
    for name_prefix in prefixes:
        quantified, objects, summary, total, comparison = analyze_one_series(
            name_prefix, scenario, greatest, setting)
        if scenario == "corte":
            # Here the audio in progress is the condition: it is the old voice that the key has to
            # cut.
            verified = [(e, a - e["ns"]) for e, a, p in quantified if a is not None and p]
            prior_items += sum(1 for _, _, p in quantified if not p)
            without_audio += sum(1 for _, a, p in quantified if a is None and p)
        else:
            verified = [(e, a - e["ns"]) for e, a, p in quantified if a is not None and not p]
            prior_items += sum(1 for _, _, p in quantified if p)
            without_audio += sum(1 for _, a, p in quantified if a is None and not p)
        lat = [x for _, x in verified]
        if print_output:
            print(line_summary(f"  {Path(name_prefix).name}", lat) +
                  f" (eventos {len(quantified)}, de todos {total}; {summary})")
        all_items += lat
        if scenario == "foco":
            for e, x in verified:
                per_object[e["objeto"]].append(x)
        if comparison:
            _, votes, de, dl = comparison
            dif_ev += de
            dif_lat += dl
    return all_items, per_object, prior_items, without_audio, dif_ev, dif_lat


def main(call_arguments):
    scenario = "foco"
    greatest = 60
    calibration_fixed = None
    output_json = False
    internal_label = None
    settings = {}
    groups = []
    i = 0
    while i < len(call_arguments):
        if call_arguments[i] == "--escenario":
            scenario = call_arguments[i + 1]
            i += 2
            continue
        if call_arguments[i] == "--maximo":
            greatest = int(call_arguments[i + 1])
            i += 2
            continue
        if call_arguments[i] == "--calibracion-ms":
            calibration_fixed = float(call_arguments[i + 1]) * 1e6
            i += 2
            continue
        if call_arguments[i] == "--interno-blindtext":
            internal_label = call_arguments[i + 1]
            i += 2
            continue
        if call_arguments[i] == "--correlacion":
            # ETIQUETA=VOZ[:PLANTILLA_MS]; the default template depends on the scenario.
            accessible_label, _, remainder = call_arguments[i + 1].partition("=")
            voice, _, template = remainder.partition(":")
            settings[accessible_label] = {"voz": voice, "plantilla_ms": float(template) if template else None}
            i += 2
            continue
        if call_arguments[i] == "--json":
            output_json = True
            i += 1
            continue
        accessible_label, _, listing = call_arguments[i].partition("=")
        groups.append((accessible_label, listing.split(",")))
        i += 1
    # Calibration: median of (external - internal) over the blindtext series, if there are any.
    calibration = calibration_fixed
    differences = []
    if calibration is None:
        for accessible_label, prefixes in groups:
            for name_prefix in prefixes:
                comparison = analyze_one_series(name_prefix, scenario, greatest, settings.get(accessible_label))[4]
                if comparison:
                    differences += comparison[3]
        if differences:
            calibration = sorted(differences)[len(differences) // 2]
    if not output_json and calibration is not None:
        print(f"calibración de la vía de observación: {calibration / 1e6:.2f} ms")
    subjects = {}
    for accessible_label, prefixes in groups:
        all_items, per_object, prior_items, without_audio, dif_ev, dif_lat = analyze_group(
            accessible_label, prefixes, scenario, greatest, not output_json, settings.get(accessible_label))
        if not output_json:
            print(line_summary("  agregado", all_items))
            if calibration is not None:
                print(line_summary("  agregado corregido (menos la calibración)",
                                    [x - calibration for x in all_items]))
            if scenario == "corte":
                print(f"  sin voz sonando en la tecla (descartados): {prior_items}; "
                      f"sin silencio después de la tecla: {without_audio}")
            else:
                print(f"  con audio en curso al llegar el evento (descartados): {prior_items}; "
                      f"sin audio después del evento: {without_audio}")
            for accessible_object, data in sorted(per_object.items()):
                print(line_summary(f"    {accessible_object}", data))
                if calibration is not None:
                    print(line_summary(f"    {accessible_object} corregido", [x - calibration for x in data]))
            if dif_lat:
                print("  validación con las marcas internas de blindtext (externa menos interna):")
                print("  " + line_summary("  diferencia del instante del evento", dif_ev))
                print("  " + line_summary("  diferencia de la latencia", dif_lat))
        subjects[accessible_label] = data_json(all_items, prior_items, without_audio, calibration)
    if internal_label and scenario == "flecha":
        latencies, silent = [], 0
        for name_prefix in dict(groups).get(internal_label, []):
            measured, missing = arrow_internal(name_prefix, greatest)
            latencies += measured
            silent += missing
        subjects[internal_label] = data_json(latencies, 0, silent, None)
        subjects[internal_label]["fuente"] = "marcas_internas"
        if not output_json:
            print(f"== {internal_label} (marcas internas: el arranque no deja silencio externo)")
            print(line_summary("  agregado", latencies))
            print(f"  sin audio después de la tecla: {silent}")
    if output_json:
        print(json.dumps({
            "escenario": scenario,
            "calibracion_ms": None if calibration is None else calibration / 1e6,
            "sujetos": subjects,
        }, ensure_ascii=False))
    return 0


def data_json(latencies, discarded_items, without_audio, calibration):
    """los percentiles crudos y, si hay calibración, los corregidos que restan la vía de observación."""
    if not latencies:
        return {"n": 0, "descartados": discarded_items, "sin_audio": without_audio}
    ms = [x / 1e6 for x in latencies]
    data = {
        "n": len(ms),
        "p50_ms": range_extent(ms, 50),
        "p95_ms": range_extent(ms, 95),
        "p99_ms": range_extent(ms, 99),
        "max_ms": max(ms),
        "min_ms": min(ms),
        "descartados": discarded_items,
        "sin_audio": without_audio,
    }
    if calibration is not None:
        repaired_entries = [x - calibration / 1e6 for x in ms]
        data["p50_corregido_ms"] = range_extent(repaired_entries, 50)
        data["p95_corregido_ms"] = range_extent(repaired_entries, 95)
    return data


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    sys.exit(main(sys.argv[1:]))
