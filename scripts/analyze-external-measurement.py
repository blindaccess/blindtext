#!/usr/bin/env python3
"""Analyzes series of the external measurement of a reader against the monitor of the null sink.

usage: scripts/analyze-external-measurement.py [--escenario foco|eco|corte|flecha|tab] [--maximo N]
        [--calibracion-ms MS] [--interno-blindtext LABEL] [--correlacion LABEL=VOICE[:MS]]
        [--json]
        LABEL=PREFIX[,PREFIX...] [LABEL=PREFIX,...]

With `--correlacion LABEL=VOICE[:TEMPLATE_MS]` (repeatable) that label is measured by normalized
cross-correlation with the raw audio (`PREFIX.pcm`, which the recorder leaves with `--crudo`). The
text that the reader should say (the typed letter in eco, the new row in flecha) is synthesized with
espeak-ng and that voice, and its place is looked for in the window after the key. That shows the
start of the new phrase even without silence before it. The template is cut to its first
milliseconds (45 in eco, 400 in flecha, or TEMPLATE_MS): the whole phrase does not fit in the search
window, and the tails of the voice differ between readers.

Each PREFIX is that of a series (the files that scripts/measure-external-focus.sh leaves). The
scenario decides the event and the end:

- foco: from the `object:state-changed:focused` event of the test application (the first two of each
  series are left out, because they are the window opening) to the first frame with signal.
- eco: from the key of the test application (`PREFIX.teclas`) to the start of the first later span
  with signal: a piece of audio apart from the previous one by at least 1 ms of silence. At 12
  characters a second the previous letter (0.54 s with espeak) is cut and leaves no silence, so the
  series run at 1.5 a second, where the start can be seen.
- flecha: from the key of the test application to the start of the span of the new row, with the
  same rule as eco, or by correlation with `--correlacion` (the new voice of blindtext starts right
  at the cut of the previous one and leaves no silence). The template is the phrase that the reader
  said according to its log (`dicho`): the first arrow after focusing the list says the ancestor
  («lista. Elemento …») and its audio starts with that word, so a template of only the row would be
  found some hundreds of milliseconds late. For the label of `--interno-blindtext` the latencies
  come from the internal marks of the reader (`PREFIX.interno`).
- corte: from the key of the test application to the end of the old voice: the span that has the
  key. The key is left out when the voice goes on until the focus changes (the key did not cut it)
  or when what ends is only a pause between words.

The time when a frame is heard is that of blindtext (`frame.rs`): the time of the cycle of the
monitor plus the place of the frame in the cycle (`T + J/48000`). An event that comes while audio is
sounding (some cycle with signal in the 40 ms before) is left out and counted apart. The percentiles
use the nearest rank, like `latency_benchmark`.

For the scenarios `foco`, `eco` and `corte` it also compares with the internal marks of the series
of blindtext (`.interno`): it estimates the offset between the clocks by a vote on pairs of events
and, for each paired event, tells the difference between the external and the internal latency. In
the scenario of focus that difference was constant, one audio cycle (21.35 ms). With the keys sent
by the virtual keyboard, the time of the key is that of the sender, and the difference went down to
1.2 ms in eco and 7.7 ms in corte. `--calibracion-ms` sets the calibration by hand (by default, that
of the scenario of focus) and the corrected figures take it from every subject. To compare readers,
the raw figures are those of the same tool. `--json` writes an object with the totals of each label,
for `gate-milestone1.py`.
"""

from __future__ import annotations

import argparse
import itertools
import json
import math
import re
import sys
from collections import defaultdict
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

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


def range_extent(sequence_set: list[Any], p: int) -> float:
    s = sorted(sequence_set)
    r = max(1, -(-p * len(s) // 100))
    return s[r - 1]


def line_summary(object_name: str, data_ns: list[Any]) -> str:
    if not data_ns:
        return f"{object_name}: no data"
    ms = [x / 1e6 for x in data_ns]
    return (
        f"{object_name}: n={len(ms)} p50 {range_extent(ms, 50):.2f} p95 {range_extent(ms, 95):.2f} "
        f"p99 {range_extent(ms, 99):.2f} max {max(ms):.2f} min {min(ms):.2f} (ms)"
    )


def read_events(file_path: str) -> list[Any]:
    events, objects = [], {}
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("evento "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            events.append({"n": int(c["n"]), "ns": int(c["ns"]), "ruta": c["ruta"]})
        elif text_line.startswith("objeto "):
            m = re.match(r"objeto n=(\d+) rol=(\S+) nombre=(.*)$", text_line)
            objects[int(m.group(1))] = (m.group(2), m.group(3).strip("'\""))
    for e in events:
        role, object_name = objects.get(e["n"], ("?", "?"))
        e["objeto"] = (
            object_name if role == "button" else ("entrada" if role == "text_box" else role)
        )
    return events


def read_keys(file_path: str, scenario: str, cut_key: str = "") -> list[Any]:
    """The keys of the scenario, without the ones that activate the window (Escape, Alt and Tab).

    The keyboard notes `tecleo: inicio` or `orden` when the script that measures starts: everything
    before is the activation of the window and does not count. The symbol of the scenario filters
    too, or `cut_key` in hexadecimal if the measurement was asked for another key.

    """
    symbols = {int(cut_key, 16)} if cut_key else SYMBOLS.get(scenario)
    line_count = Path(file_path).read_text(encoding="utf-8").splitlines()
    # Without a marker (old series) all the keys of the scenario's symbol are taken.
    there_is_marker = any(l.startswith(("tecleo: inicio", "orden ")) for l in line_count)
    starts = not there_is_marker
    keycaps = []
    for text_line in line_count:
        if text_line == "escenario: fin":
            break
        if text_line.startswith(("tecleo: inicio", "orden ")):
            starts = True
            continue
        if not starts or not text_line.startswith("tecla "):
            continue
        c = dict(re.findall(r"(\w+)=(\S+)", text_line))
        if symbols is not None and int(c["simbolo"]) not in symbols:
            continue
        keycaps.append({"n": int(c["n"]), "ns": int(c["ns"]), "simbolo": int(c["simbolo"])})
    return keycaps


def read_segments(file_path: str) -> list[Any]:
    """The spans with signal that the recorder left: [(start time, end time)]."""
    spans = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("tramo "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            # Its hour is not known: a key that waits for it counts as one without an answer.
            if c.get("dudoso") == "1" or int(c["ns_fin"]) < int(c["ns_inicio"]):
                continue
            # An end that the recorder did not confirm never comes.
            end = math.inf if c.get("incompleto") == "1" else int(c["ns_fin"])
            spans.append((int(c["ns_inicio"]), end))
    return spans


def next_times(items: list[Any], everything: list[Any]) -> list[Any]:
    """The time of what follows each one: until then, what sounds is its own answer and nobody
    else's."""
    times = sorted(entry["ns"] for entry in everything)
    return [next((ns for ns in times if ns > entry["ns"]), None) for entry in items]


def measure_segments(
    keycaps: list[Any], spans: list[Any], everything: list[Any] | None = None
) -> list[Any]:
    """For each key: (key, start time of the first later span or None, False).

    A span is a piece with signal apart from the previous one by at least 5 ms of silence, so its
    start is where the new phrase begins to be heard, even if the previous one was cut in the middle
    of a cycle. The «previous audio» leaves nothing out: the start that is looked for comes after
    the key.

    """
    results = []
    for key_button, following in zip(keycaps, next_times(keycaps, everything or keycaps)):
        t = key_button["ns"]
        startup_layer = next(
            (startup_state for startup_state, _ in spans if startup_state >= t), None
        )
        if startup_layer is not None and following is not None and startup_layer >= following:
            startup_layer = None
        results.append((key_button, startup_layer, False))
    return results


def read_blocks(file_path: str) -> tuple[Any, Any]:
    blocks, summary = [], ""
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("bloque "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            ns, first_entry, last_item = int(c["ns"]), int(c["primera"]), int(c["ultima"])
            blocks.append(
                (
                    ns,
                    ns + first_entry * 1_000_000_000 // FREQUENCY,
                    ns + last_item * 1_000_000_000 // FREQUENCY,
                )
            )
        elif text_line.startswith("resumen "):
            summary = text_line.strip()
    return blocks, summary


def was_sounding(t: int, blocks: list[Any]) -> bool:
    """Tells if something was sounding when the event came. A block that starts before is not
    enough: its first sample with signal may already be the answer."""
    return any(first < t and last >= t - WINDOW_PREVIOUS_NS for _, first, last in blocks)


def measure_first(
    events: list[Any], blocks: list[Any], everything: list[Any] | None = None
) -> list[Any]:
    """For each event: (event, time of the first frame with signal or None, had_previous_audio)."""
    results = []
    startup_state = 0
    for e, following in zip(events, next_times(events, everything or events)):
        t = e["ns"]
        prior_state = was_sounding(t, blocks)
        audible = None
        while startup_state < len(blocks) and blocks[startup_state][1] < t - CYCLE_NS:
            startup_state += 1
        for b in blocks[startup_state:]:
            if b[1] >= t:
                audible = b[1] if following is None or b[1] < following else None
                break
        results.append((e, audible, prior_state))
    return results


def measure_cutoff(keycaps: list[Any], blocks: list[Any], focuses: list[Any]) -> list[Any]:
    """For each key: (key, time of the last sample of the old voice or None, had_previous_audio).

    The old voice is the phrase that sounded when the key came. The next phrase starts with the
    change of focus. If a pause of at least SILENCE_CUTOFF_NS is left between the last audible
    sample and that change, the voice was cut there. If the audio goes on until the next phrase, the
    key did not cut it and is left out. The pauses between words do not count: it always sounds
    again before the change.

    """
    results = []
    for key_button in keycaps:
        t = key_button["ns"]
        prior_state = was_sounding(t, blocks)
        following_items = [
            navigation_target for navigation_target in focuses if navigation_target > t
        ]
        end_phrase = min(following_items) if following_items else t + WINDOW_CUTOFF_NS
        within = [b for b in blocks if t <= b[1] < end_phrase]
        end_point = None
        if within and end_phrase - within[-1][2] >= SILENCE_CUTOFF_NS:
            end_point = within[-1][2]
        results.append((key_button, end_point, prior_state))
    return results


def measure_cutoff_segments(
    keycaps: list[Any], spans: list[Any], blocks: list[Any], focuses: list[Any]
) -> list[Any]:
    """For each key: (key, time of the last sample of the old voice or None, had_previous_audio).

    The old voice ends in the span that has the key: the key cuts it there, and what comes later is
    the next phrase or the echo of the key itself. It is left out when the audio goes on until the
    change of focus (the key did not cut) and when the pause is only between words: in both cases
    the last sample before the change of focus is right next to it.

    """
    results = []
    for key_button in keycaps:
        t = key_button["ns"]
        prior_state = was_sounding(t, blocks)
        following_items = [
            navigation_target for navigation_target in focuses if navigation_target > t
        ]
        end_phrase = min(following_items) if following_items else t + WINDOW_CUTOFF_NS
        within = [
            range_segment for range_segment in spans if range_segment[0] <= t <= range_segment[1]
        ]
        # A sound that is still there just before the focus was not cut, wherever its span ends.
        goes_on = any(
            first < end_phrase and last > max(t, end_phrase - SILENCE_CUTOFF_NS)
            for first, last in spans
        )
        later_items = [
            range_segment for range_segment in spans if t <= range_segment[1] < end_phrase
        ]
        end_point = None
        if within and later_items and not goes_on:
            end_point = within[0][1]
            if end_point <= t:
                end_point = None
        results.append((key_button, end_point, prior_state))
    return results


def focus_after(key_button: int, limit: int | None, events: list[tuple[int, int]]) -> int | None:
    """The cause of the first focus after the key, if it came before the next key: a later one
    belongs to another key."""
    moment, cause = next(((ns, c) for ns, c in events if ns > key_button), (None, None))
    if moment is None or (limit is not None and moment >= limit):
        return None
    return cause


def arrow_internal(name_prefix: str | Path, greatest: int | None = None) -> tuple[Any, int]:
    """(latencies, keys without audio). Measures from the key to the first audible frame of the row.

    It uses the internal marks of the reader. It is for blindtext in the scenario of the arrow: its
    new voice starts right at the cut of the previous one, without silence, so the external observer
    cannot see the start. Each key that the input thread marks (tecla_llegada) is paired with the
    change of focus that follows it and its first audible frame.

    """
    marks = defaultdict(dict)
    for text_line in Path(f"{name_prefix}.interno").read_text(encoding="utf-8").splitlines():
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    keycaps = sorted(v["tecla_llegada"] for v in marks.values() if "tecla_llegada" in v)
    focuses = sorted(
        (v["evento_recibido"], cause) for cause, v in marks.items() if "evento_recibido" in v
    )
    latencies = []
    # The next key of the whole series ends the answer of each one, so no focus serves two.
    limits = [*keycaps[1:], None]
    keycaps = keycaps[:greatest]
    for key_button, limit in zip(keycaps, limits):
        cause = focus_after(key_button, limit, focuses)
        if cause is None:
            continue
        audio = marks[cause].get("primer_cuadro_audible")
        if audio is not None and audio >= key_button:
            latencies.append(audio - key_button)
    return latencies, len(keycaps) - len(latencies)


def phrases_per_arrow(file_path: str) -> list[Any]:
    """The phrase that blindtext said at each arrow, in the order of the keys.

    Pairs each key with the first cause made after it (the same rule as the reading of the internal
    marks) and takes the phrase of the log (`dicho`). The phrase is what starts after the key: the
    first arrow after focusing the list says the ancestor («lista. Elemento …») and not only the
    row, and its audio starts with that word.

    """
    marks = defaultdict(dict)
    phrases = {}
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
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
    for key_button, limit in zip(keycaps, [*keycaps[1:], None]):
        phrase = phrases.get(focus_after(key_button, limit, events))
        # Only the arrows, in order: the internal one also notes the session keys, which do not
        # announce a row.
        stated_values.append(phrase if phrase and "Elemento " in phrase else None)
    # An arrow without an answer keeps its place between the others.
    rows = [place for place, phrase in enumerate(stated_values) if phrase]
    return stated_values[rows[0] : rows[-1] + 1] if rows else []


def measure_correlation(
    keycaps: list[Any],
    pcm: str,
    scenario: str,
    setting: dict[str, Any] | None,
    everything: list | None = None,
) -> list[Any]:
    """For each key: (key, start time of the new phrase by correlation, False).

    Synthesizes the expected text with the voice of the reader and looks for its place in the raw
    audio of the sink with normalized cross-correlation. It finds the start even without silence
    before it: the template is the waveform of the phrase and not a threshold of energy. `setting`
    has the voice of espeak-ng and, if given, the milliseconds of the template and the phrases that
    the reader said.

    """
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start

    voice, phrases = setting["voz"], setting.get("frases")
    startup_state = time_start(pcm, None)
    event_signal = read_raw(pcm, FREQUENCY_GRAPH)
    # The typing rhythm decides how long the audible letter lasts: at 12 per second the previous one
    # is cut at 83 ms, so the template and the search have to fit in that gap.
    everything = everything or keycaps
    intervals = [b["ns"] - a["ns"] for a, b in itertools.pairwise(everything)]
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
            phrase = (
                stated_value or f"Elemento {number + 1} de la lista de prueba, elemento de lista"
            )
            template_ms, pane, threshold = 400, 1_600_000_000, 0.4
        if setting.get("plantilla_ms"):
            template_ms = setting["plantilla_ms"]
        template = synthesize(phrase, "espeak-ng", FREQUENCY_GRAPH, template_ms, voice)
        first = max(0, round((t - startup_state) * FREQUENCY_GRAPH / 1_000_000_000))
        last = min(
            len(event_signal), round((t + pane - startup_state) * FREQUENCY_GRAPH / 1_000_000_000)
        )
        if following is not None:
            # An answer starts before the next key, also when that key is out of the series.
            starts = round((following - startup_state) * FREQUENCY_GRAPH / 1_000_000_000) - first
            last = min(last, first + starts + template.size - 1)
        if template.size == 0 or last - first < template.size:
            results.append((key_button, None, False))
            continue
        input_values = correlation(template, event_signal[first:last])
        if input_values.size == 0:
            results.append((key_button, None, False))
            continue
        # The start is the best alignment: the first position that passes the threshold is moved
        # forward a few milliseconds to the best fit (tested against blindtext's internal marks).
        item_position = int(input_values.argmax())
        if float(input_values[item_position]) < threshold:
            results.append((key_button, None, False))
            continue
        startup_layer = startup_state + round(
            (first + item_position) * 1_000_000_000 / FREQUENCY_GRAPH
        )
        results.append((key_button, startup_layer, False))
    return results


def read_internal(file_path: str, stages: tuple[str, str]) -> dict[str, Any]:
    """The causes of blindtext with both marks: {cause: (time of the first, time of the end)}."""
    marks = defaultdict(dict)
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    startup_state, end_point = stages
    return {
        k: (v[startup_state], v[end_point])
        for k, v in marks.items()
        if startup_state in v and end_point in v
    }


def read_internal_arrow(file_path: str) -> dict[Any, Any]:
    """The arrows of blindtext: {n: (time of the key, start time of the new row)}.

    The `tecla_llegada` mark of each arrow is in the cause of the object that had the focus, and the
    next cause is the new row: its `primer_cuadro_audible` is the start that is measured. The old
    causes also have a mark of a key (the one that cut them), so the pair is the first cause made
    after the key, and not the cause of the mark.

    """
    marks = defaultdict(dict)
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("marca: "):
            c = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(c["causa"])][c["nombre"]] = int(c["nanos"])
    events = sorted(
        (v["evento_recibido"], cause) for cause, v in marks.items() if "evento_recibido" in v
    )
    keycaps = sorted({v["tecla_llegada"] for v in marks.values() if "tecla_llegada" in v})
    pairs = {}
    for number, (key_button, limit) in enumerate(zip(keycaps, [*keycaps[1:], None])):
        cause = focus_after(key_button, limit, events)
        if cause is None:
            continue
        audio = marks[cause].get("primer_cuadro_audible")
        if audio is not None and audio >= key_button:
            pairs[number] = (key_button, audio)
    return pairs


def internal_of_scenario(file_path: str, scenario: str) -> dict[str, Any] | None:
    """The internal causes that can be paired with the external event of the scenario, if any."""
    if scenario == "flecha":
        return read_internal_arrow(file_path)
    stages = STAGES_INTERNAL.get(scenario)
    return read_internal(file_path, stages) if stages else None


def estimate_offset(external_items: list[Any], inner: list[Any]) -> tuple[Any, int]:
    """Offset `external - internal` by a vote in buckets of 2 ms. Gives back (offset, votes)."""
    votes = defaultdict(list)
    for e in external_items:
        for i in inner:
            d = e - i
            votes[d // 2_000_000].append(d)
    cube = max(votes, key=lambda k: len(votes[k]))
    candidates = sorted(votes[cube])
    return candidates[len(candidates) // 2], len(candidates)


def compare_with_internal(
    quantified: list[Any],
    internal: dict[str, Any],
    audio_previous_expected: bool = False,
    everything: list[Any] | None = None,
) -> tuple[Any, Any, Any, Any] | None:
    """Pairs external events with internal causes. Gives back the differences of latency and of
    time. The clocks are aligned with every event, and the differences are only of the measured
    ones."""
    if not quantified or not internal:
        return None
    time_difference, votes = estimate_offset(
        [e["ns"] for e in everything or [e for e, _, _ in quantified]],
        [i[0] for i in internal.values()],
    )
    per_time = sorted(internal.values())
    dif_event, dif_latency = [], []
    for e, audible, prior_state in quantified:
        if audible is None or prior_state != audio_previous_expected:
            continue
        internal_key, internal_end = min(
            per_time, key=lambda couple: abs(couple[0] + time_difference - e["ns"])
        )
        if abs(internal_key + time_difference - e["ns"]) > 10_000_000:
            continue
        dif_event.append(e["ns"] - (internal_key + time_difference))
        dif_latency.append((audible - e["ns"]) - (internal_end - internal_key))
    return time_difference, votes, dif_event, dif_latency


def analyze_one_series(
    name_prefix: str | Path, scenario: str, greatest: int, setting: dict[str, Any] | None = None
) -> tuple[Any, Any, Any, int, Any]:
    blocks, summary = read_blocks(f"{name_prefix}.bloques")
    internal_path = Path(f"{name_prefix}.interno")
    if scenario == "foco":
        events = read_events(f"{name_prefix}.eventos")
        everyone = [e for e in events if e["ruta"].startswith(PATH_APP)]
        quantified = measure_first(everyone[DISCARDED_TO_THE_START:][:greatest], blocks, everyone)
        objects = everyone[DISCARDED_TO_THE_START:][:greatest]
        comparison = None
        if internal_path.exists():
            comparison = compare_with_internal(
                quantified,
                read_internal(str(internal_path), STAGES_INTERNAL["foco"]),
                everything=events,
            )
        return quantified, objects, summary, len(events), comparison
    every_key = read_keys(f"{name_prefix}.teclas", scenario)
    keycaps = every_key[:greatest]
    segments_path = Path(f"{name_prefix}.tramos")
    pcm_path = Path(f"{name_prefix}.pcm")
    if scenario == "corte":
        focuses = sorted(
            e["ns"] for e in read_events(f"{name_prefix}.eventos") if e["ruta"].startswith(PATH_APP)
        )
        if segments_path.exists():
            quantified = measure_cutoff_segments(
                keycaps, read_segments(str(segments_path)), blocks, focuses
            )
        else:
            quantified = measure_cutoff(keycaps, blocks, focuses)
    elif scenario in ("eco", "flecha") and setting:
        # another method would give figures that nobody compared with the voice that was asked for
        if not pcm_path.exists():
            raise SystemExit(
                f"error: {pcm_path} is missing, and without the audio there is no correlation"
            )
        # On an arrow the template is the phrase the reader announced, if the journal has it: the
        # first arrow says the ancestor before the row, and measuring only the row delays it.
        phrases = None
        if scenario == "flecha" and internal_path.exists():
            stated_values = phrases_per_arrow(str(internal_path))
            # The first causes of the session also name rows: the arrows are the last ones.
            enough = len(stated_values) >= len(every_key)
            aligned = stated_values[-len(every_key) :] if enough else None
            phrases = aligned[: len(keycaps)] if aligned else None
        expected = setting | {"frases": phrases}
        quantified = measure_correlation(keycaps, str(pcm_path), scenario, expected, every_key)
    elif scenario in ("eco", "flecha", "tab") and segments_path.exists():
        quantified = measure_segments(keycaps, read_segments(str(segments_path)), every_key)
    else:
        quantified = measure_first(keycaps, blocks, every_key)
    comparison = None
    internal = (
        internal_of_scenario(str(internal_path), scenario) if internal_path.exists() else None
    )
    if internal:
        comparison = compare_with_internal(
            quantified, internal, audio_previous_expected=scenario == "corte"
        )
    return quantified, keycaps, summary, len(keycaps), comparison


@dataclass
class Group:
    """What was measured of a reader: its latencies, and what was left out."""

    latencies: list[int] = field(default_factory=list)
    per_object: dict[str, list[int]] = field(default_factory=lambda: defaultdict(list))
    prior_items: int = 0
    without_audio: int = 0
    event_differences: list[int] = field(default_factory=list)
    latency_differences: list[int] = field(default_factory=list)


@dataclass(frozen=True)
class Options:
    """What is asked of every series."""

    scenario: str
    greatest: int
    prints: bool


def analyze_group(
    accessible_label: str,
    prefixes: list[str],
    options: Options,
    setting: dict[str, Any] | None = None,
) -> Group:
    group = Group()
    if options.prints:
        print(f"== {accessible_label}")
    # In a cutoff the audio in progress is the condition: it is the old voice that the key has to
    # cut.
    expects_audio = options.scenario == "corte"
    for name_prefix in prefixes:
        quantified, _objects, summary, total, comparison = analyze_one_series(
            name_prefix, options.scenario, options.greatest, setting
        )
        valid = [(e, a) for e, a, p in quantified if bool(p) == expects_audio]
        verified = [(e, a - e["ns"]) for e, a in valid if a is not None]
        group.prior_items += len(quantified) - len(valid)
        group.without_audio += len(valid) - len(verified)
        lat = [x for _, x in verified]
        if options.prints:
            print(
                line_summary(f"  {Path(name_prefix).name}", lat)
                + f" (eventos {len(quantified)}, of all {total}; {summary})"
            )
        group.latencies += lat
        if options.scenario == "foco":
            for e, x in verified:
                group.per_object[e["objeto"]].append(x)
        if comparison:
            _, _votes, de, dl = comparison
            group.event_differences += de
            group.latency_differences += dl
    return group


# LABEL=VOICE[:TEMPLATE_MS]; the default template depends on the scenario.
def read_correlation(text: str) -> tuple[str, dict[str, Any]]:
    accessible_label, _, remainder = text.partition("=")
    voice, _, template = remainder.partition(":")
    return accessible_label, {
        "voz": voice,
        "plantilla_ms": float(template) if template else None,
    }


# LABEL=SERIES[,SERIES...]
def read_group(text: str) -> tuple[str, list[str]]:
    accessible_label, _, listing = text.partition("=")
    return accessible_label, listing.split(",")


def parse_arguments(call_arguments: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("groups", nargs="*", type=read_group, metavar="LABEL=SERIES")
    parser.add_argument("--escenario", default="foco", dest="scenario")
    parser.add_argument("--maximo", type=int, default=60, dest="greatest")
    parser.add_argument("--calibracion-ms", type=float, dest="calibration_ms")
    parser.add_argument("--interno-blindtext", dest="internal_label")
    parser.add_argument(
        "--correlacion", action="append", default=[], type=read_correlation, dest="correlations"
    )
    parser.add_argument("--json", action="store_true", dest="output_json")
    return parser.parse_intermixed_args(call_arguments)


# The median of external minus internal in the series of blindtext, if there are any.
def measure_calibration(
    groups: list[tuple[str, list[str]]], options: Options, settings: dict[str, Any]
) -> int | None:
    differences = []
    for accessible_label, prefixes in groups:
        for name_prefix in prefixes:
            comparison = analyze_one_series(
                name_prefix, options.scenario, options.greatest, settings.get(accessible_label)
            )[4]
            if comparison:
                differences += comparison[3]
    return sorted(differences)[len(differences) // 2] if differences else None


# Prints the total of a reader, with the calibration and with what was left out.
def print_group(group: Group, scenario: str, calibration: float | None) -> None:
    print(line_summary("  total", group.latencies))
    if calibration is not None:
        corrected = [x - calibration for x in group.latencies]
        print(line_summary("  corrected total (minus the calibration)", corrected))
    if scenario == "corte":
        print(
            f"  no voice sounding at the key (left out): {group.prior_items}; "
            f"no silence after the key: {group.without_audio}"
        )
    else:
        print(
            f"  with audio sounding when the event came (left out): {group.prior_items}; "
            f"no audio after the event: {group.without_audio}"
        )
    for accessible_object, data in sorted(group.per_object.items()):
        print(line_summary(f"    {accessible_object}", data))
        if calibration is not None:
            corrected = [x - calibration for x in data]
            print(line_summary(f"    {accessible_object} corrected", corrected))
    if group.latency_differences:
        print("  check with the internal marks of blindtext (external minus internal):")
        print("  " + line_summary("  difference of the time of the event", group.event_differences))
        print("  " + line_summary("  difference of the latency", group.latency_differences))


# The arrows of blindtext by its internal marks, because their start leaves no external silence.
def internal_arrows(label: str, prefixes: list[str], options: Options) -> dict[str, Any]:
    latencies, silent = [], 0
    for name_prefix in prefixes:
        measured, missing = arrow_internal(name_prefix, options.greatest)
        latencies += measured
        silent += missing
    if options.prints:
        print(f"== {label} (internal marks: the start leaves no external silence)")
        print(line_summary("  total", latencies))
        print(f"  no audio after the key: {silent}")
    return data_json(latencies, 0, silent, None) | {"fuente": "marcas_internas"}


def main(call_arguments: list[str]) -> int:
    args = parse_arguments(call_arguments)
    options = Options(args.scenario, args.greatest, not args.output_json)
    settings = dict(args.correlations)
    if args.calibration_ms is not None:
        calibration = args.calibration_ms * 1e6
    else:
        calibration = measure_calibration(args.groups, options, settings)
    if options.prints and calibration is not None:
        print(f"calibration of the path of the observation: {calibration / 1e6:.2f} ms")
    subjects = {}
    for label, prefixes in args.groups:
        group = analyze_group(label, prefixes, options, settings.get(label))
        if options.prints:
            print_group(group, options.scenario, calibration)
        subjects[label] = data_json(
            group.latencies, group.prior_items, group.without_audio, calibration
        )
    if args.internal_label and options.scenario == "flecha":
        prefixes = dict(args.groups).get(args.internal_label, [])
        subjects[args.internal_label] = internal_arrows(args.internal_label, prefixes, options)
    if args.output_json:
        outcome = {
            "escenario": options.scenario,
            "calibracion_ms": None if calibration is None else calibration / 1e6,
            "sujetos": subjects,
        }
        print(json.dumps(outcome, ensure_ascii=False))
    return 0


def data_json(
    latencies: list[Any], discarded_items: int, without_audio: int, calibration: float | None
) -> dict[str, Any]:
    """The raw percentiles and, with a calibration, the corrected ones, which take away the path of
    the observation."""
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
