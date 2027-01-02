#!/usr/bin/env python3
"""Generates the Spanish names again from pinned Unicode sources, without network."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
import unicodedata
import xml.etree.ElementTree as ET
from collections.abc import Iterable
from pathlib import Path
from typing import Any

# Also when Python is told to leave out the folder of the script.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from plain_files import read_plain, replace_together  # its folder is put before

COMMIT_CLDR = "96e54b273d2da4ec6fbad350ba19ff23fa24a588"
PROVENANCE = "recursos/unicode/procedencia-emojis.json"
CATALOG = "crates/messages/src/emojis/catalog.rs"
PROPERTIES = "crates/messages/src/emojis/properties.rs"
COMPONENTS = "crates/messages/src/emojis/component_parts.rs"
# Several times what any of the three takes.
MAXIMUM_OUTPUT = 16 << 20
# The sources have less than one megabyte each.
MAXIMUM_SOURCE = 4 << 20
ASCII_EXCLUDED = "0123456789#*"
GROUPS_GCB = {
    "EXTENSIONS": ("Extend", "SpacingMark"),
    "GRAPHEME_PREFIXES": ("Prepend",),
    "GRAPHEME_CONTROLS": ("Control", "CR", "LF"),
}
VALUES_GCB = {
    "Prepend",
    "CR",
    "LF",
    "Control",
    "Extend",
    "Regional_Indicator",
    "SpacingMark",
    "L",
    "V",
    "T",
    "LV",
    "LVT",
    "ZWJ",
    "Other",
}
STATES = ("fully-qualified", "minimally-qualified", "unqualified", "component")
PATHS = {
    "es.xml": "recursos/unicode/cldr-49/es.xml",
    "es-derivados.xml": "recursos/unicode/cldr-49/es-derivados.xml",
    "LICENSE-UNICODE": "recursos/unicode/cldr-49/LICENSE-UNICODE",
    "emoji-test.txt": "recursos/unicode/emoji-18.0/emoji-test.txt",
    "GraphemeBreakProperty.txt": "recursos/unicode/emoji-18.0/GraphemeBreakProperty.txt",
}
PATHS_CLDR = {
    "es.xml": "common/annotations/es.xml",
    "es-derivados.xml": "common/annotationsDerived/es.xml",
    "LICENSE-UNICODE": "LICENSE",
}


class ErrorCatalog(ValueError):
    """A source is not valid, or what was generated is not reproducible."""


def require(condition: bool, correspondence: str) -> None:
    if not condition:
        raise ErrorCatalog(correspondence)


def url_expected(object_name: str) -> str:
    if object_name == "emoji-test.txt":
        return "https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt"
    if object_name == "GraphemeBreakProperty.txt":
        return "https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakProperty.txt"
    return f"https://raw.githubusercontent.com/unicode-org/cldr/{COMMIT_CLDR}/{PATHS_CLDR[object_name]}"


def read_provenance(root: Path) -> dict[str, Any]:
    data = json.loads(read_plain(root / PROVENANCE, MAXIMUM_SOURCE).decode("utf-8"))
    expected_values = {
        "version_cldr": "49",
        "version_emoji": "18.0",
        "idioma": "es",
        "commit_cldr": COMMIT_CLDR,
        "licencia": "Unicode-3.0",
        "version_ucd": "18.0.0",
    }
    for data_field, anticipated in expected_values.items():
        require(data.get(data_field) == anticipated, f"Invalid origin: {data_field}")
    require(set(data["fuentes"]) == set(PATHS), "Invalid list of sources")
    index_card = data["fuentes"]["GraphemeBreakProperty.txt"]
    require(index_card.get("licencia") == "Unicode-3.0", "Invalid GCB license")
    require(index_card.get("aviso") == "© 2026 Unicode®, Inc.", "Invalid GCB notice")
    require(
        index_card.get("terminos") == "https://www.unicode.org/terms_of_use.html",
        "Invalid GCB terms",
    )
    require(
        index_card.get("licencia_completa") == PATHS["LICENSE-UNICODE"],
        "Invalid path of the GCB license",
    )
    return data


def read_sources(root: Path) -> dict[Any, Any]:
    provenance = read_provenance(root)
    source_items = {}
    for object_name, file_path in PATHS.items():
        index_card = provenance["fuentes"][object_name]
        require(index_card["ruta"] == file_path, f"Path not pinned: {object_name}")
        require(index_card["url"] == url_expected(object_name), f"URL not pinned: {object_name}")
        contents_value = read_plain(root / file_path, MAXIMUM_SOURCE)
        require(len(contents_value) == index_card["bytes"], f"Invalid size: {object_name}")
        require(
            hashlib.sha256(contents_value).hexdigest() == index_card["sha256"],
            f"Invalid hash: {object_name}",
        )
        source_items[object_name] = contents_value.decode("utf-8")
    require(
        "SPDX-License-Identifier: Unicode-3.0" in source_items["LICENSE-UNICODE"],
        "The Unicode-3.0 license is missing",
    )
    return source_items


def sin_selector(sequence_chain: str) -> str:
    return sequence_chain.replace("\ufe0f", "")


def incorporate_name(names: dict[Any, Any], sequence_chain: str, object_name: str) -> None:
    require(bool(sequence_chain), "Empty TTS key")
    require(
        not any(unicodedata.category(c) in ("Cc", "Cs") for c in sequence_chain),
        "The TTS key has control characters",
    )
    require(bool(object_name.strip()), "Empty TTS name")
    require(object_name == object_name.strip(), "The TTS name has spaces around it")
    require(
        not any(unicodedata.category(c).startswith("C") for c in object_name),
        "The TTS name has control characters",
    )
    keycode = sin_selector(sequence_chain)
    require(bool(keycode), "The TTS key has no content")
    previous = names.get(keycode)
    require(previous is None or previous == object_name, "The TTS names contradict each other")
    names[keycode] = object_name


def extract_names(texts: list[Any]) -> dict[Any, Any]:
    names = {}
    for spoken_text in texts:
        document_value = ET.fromstring(spoken_text)  # noqa: S314 # a file of this repository
        language = document_value.find("./identity/language")
        require(language is not None and language.get("type") == "es", "Invalid CLDR language")
        for annotation in document_value.findall("./annotations/annotation[@type='tts']"):
            object_name = annotation.text or ""
            if object_name in ("↑↑↑", "∅∅∅"):
                continue
            incorporate_name(names, annotation.get("cp", ""), object_name)
    return names


def extract_sequences(spoken_text: str) -> list[Any]:
    require("# Version: 18.0" in spoken_text.splitlines(), "Invalid Emoji version")
    records = []
    for text_line in spoken_text.splitlines():
        primary = text_line.partition("#")[0].strip()
        if not primary:
            continue
        codes, separator, current_status = primary.partition(";")
        current_status = current_status.strip()
        require(bool(separator) and current_status in STATES, "Invalid Emoji record")
        sequence_chain = "".join(chr(int(source_code, 16)) for source_code in codes.split())
        require(bool(sequence_chain), "Empty Emoji sequence")
        require(not any(0xD800 <= ord(c) <= 0xDFFF for c in sequence_chain), "Emoji surrogate")
        records.append((sequence_chain, current_status))
    return records


def select_catalog(names: dict[Any, Any], records: list[Any]) -> tuple[Any, Any, Any]:
    catalog = {}
    states = {}
    without_tts = dict.fromkeys(STATES, 0)
    for sequence_chain, current_status in records:
        require(
            sequence_chain not in states or states[sequence_chain] == current_status,
            "Repeated sequence with another state",
        )
        states[sequence_chain] = current_status
        object_name = names.get(sin_selector(sequence_chain))
        if object_name is None:
            without_tts[current_status] += 1
            continue
        catalog[sequence_chain] = object_name
    require(without_tts["fully-qualified"] == 0, "A fully-qualified sequence has no TTS")
    pairs = sorted(catalog.items(), key=lambda couple: couple[0].encode("utf-8"))
    return pairs, states, without_tts


def count_states(records: Iterable[tuple[str, str]]) -> dict[str, int]:
    counts = dict.fromkeys(STATES, 0)
    for _, current_status in records:
        counts[current_status] += 1
    return counts


def maximum_bytes(texts: Iterable[str]) -> int:
    return max((len(spoken_text.encode("utf-8")) for spoken_text in texts), default=0)


def summary_statistics(
    names: dict[Any, Any],
    records: list[Any],
    pairs: list[tuple[Any, Any]],
    states: dict[Any, Any],
    without_tts: dict[str, int],
) -> dict[str, Any]:
    return {
        "tts_cldr": len(names),
        "registros_emoji": len(records),
        "secuencias_catalogo": len(pairs),
        "registros_por_estado": count_states(records),
        "catalogo_por_estado": count_states((s, states[s]) for s, _ in pairs),
        "sin_tts_por_estado": without_tts,
        "max_secuencia_bytes": maximum_bytes(s for s, _ in pairs),
        "max_nombre_bytes": maximum_bytes(n for _, n in pairs),
    }


def literal_rust(spoken_text: str) -> str:
    return json.dumps(spoken_text, ensure_ascii=False)


def generate_rust(pairs: list[tuple[Any, Any]], summary: dict[str, Any]) -> bytes:
    line_count = [
        "// Generated by scripts/generate-emojis.py; do not edit by hand.",
        "// Data derived and modified from Unicode CLDR 49 and Emoji 18.0, language es.",
        "// Copyright © 1991–2026 Unicode, Inc. SPDX-License-Identifier: Unicode-3.0.",
        "// Full license: recursos/unicode/cldr-49/LICENSE-UNICODE.",
        f"// Provenance and hashes: {PROVENANCE}.",
        "// It does not attest that a reader makes it understandable.",
        "// Deterministic summary: " + json.dumps(summary, ensure_ascii=False, sort_keys=True),
        "pub(super) const EMOJIS: &[(&str, &str)] = &[",
    ]
    line_count.extend(f"    ({literal_rust(s)}, {literal_rust(n)})," for s, n in pairs)
    line_count.append("];\n")
    return format_rust("\n".join(line_count))


def format_rust(source_code: str) -> bytes:
    outcome = subprocess.run(
        [
            "rustfmt",
            "--edition",
            "2024",
            "--emit",
            "stdout",
            "--config",
            "max_width=100,newline_style=Unix",
        ],
        cwd=Path(__file__).resolve().parents[1],
        input=source_code,
        capture_output=True,
        text=True,
        check=True,
    )
    return outcome.stdout.encode("utf-8")


def read_interval(spoken_text: str) -> tuple[Any, Any]:
    found = re.fullmatch(r"([0-9A-F]{4,6})(?:\.\.([0-9A-F]{4,6}))?", spoken_text)
    require(found is not None, "Malformed GCB range")
    startup_state = int(found.group(1), 16)
    end_point = int(found.group(2) or found.group(1), 16)
    require(0 <= startup_state <= end_point <= 0x10FFFF, "GCB range out of bounds")
    return startup_state, end_point


def validate_overlaps(intervals: Iterable[tuple[int, int]]) -> None:
    last_entry = -1
    for startup_state, end_point in sorted(intervals):
        require(startup_state > last_entry, "The GCB ranges overlap")
        last_entry = end_point


def extract_properties(spoken_text: str) -> dict[str, list[Any]]:
    line_count = spoken_text.splitlines()
    require(
        bool(line_count) and line_count[0] == "# GraphemeBreakProperty-18.0.0.txt",
        "Invalid GCB version",
    )
    require(
        "# © 2026 Unicode®, Inc." in spoken_text.splitlines(), "The GCB Unicode notice is missing"
    )
    require(
        "https://www.unicode.org/terms_of_use.html" in spoken_text,
        "The GCB Unicode terms are missing",
    )
    properties = {input_value: [] for input_value in VALUES_GCB}
    for text_line in spoken_text.splitlines():
        primary = text_line.partition("#")[0].strip()
        if not primary:
            continue
        range_extent, separator, property = primary.partition(";")
        property = property.strip()
        require(bool(separator) and property in VALUES_GCB, "Invalid GCB property")
        startup_state, end_point = read_interval(range_extent.strip())
        preceding = properties[property]
        require(
            not preceding or startup_state > preceding[-1][1], "The GCB ranges are not in order"
        )
        preceding.append((startup_state, end_point))
    validate_overlaps(interval for ranges in properties.values() for interval in ranges)
    return properties


def merge_intervals(intervals: Iterable[tuple[int, int]]) -> list[Any]:
    merged = []
    for startup_state, end_point in sorted(intervals):
        require(0 <= startup_state <= end_point <= 0x10FFFF, "GCB range out of bounds")
        if merged:
            previous_start, prior_end = merged[-1]
            require(startup_state > prior_end, "The GCB ranges overlap")
            if startup_state == prior_end + 1:
                merged[-1] = (previous_start, end_point)
                continue
        merged.append((startup_state, end_point))
    return merged


def group_properties(properties: dict[str, list[Any]]) -> dict[str, Any]:
    return {
        object_name: merge_intervals(interval for p in input_values for interval in properties[p])
        for object_name, input_values in GROUPS_GCB.items()
    }


def generate_tables_intervals(groups: dict[str, Any], source_object: str, limitation: str) -> bytes:
    line_count = [
        "// Generated and modified by scripts/generate-emojis.py; do not edit by hand.",
        "// Copyright © 2026 Unicode®, Inc. SPDX-License-Identifier: Unicode-3.0.",
        f"// Source: {source_object}.",
        "// Full license: recursos/unicode/cldr-49/LICENSE-UNICODE.",
        f"// Provenance and hashes: {PROVENANCE}.",
        f"// Inclusive ranges; {limitation}.",
    ]
    for object_name, ranges in groups.items():
        line_count.append(f"pub(super) const {object_name}: &[(u32, u32)] = &[")
        line_count.extend(
            f"    (0x{startup_state:04X}, 0x{end_point:04X}),"
            for startup_state, end_point in ranges
        )
        line_count.append("];\n")
    return format_rust("\n".join(line_count))


def generate_properties(groups: dict[str, Any]) -> bytes:
    return generate_tables_intervals(
        groups,
        "Unicode 18.0.0, GraphemeBreakProperty.txt",
        "they do not implement the full UAX #29",
    )


def candidates_emoji(records: list[Any]) -> list[tuple[int, int]]:
    points = {
        ord(character)
        for sequence_chain, _ in records
        for character in sequence_chain
        if character not in ASCII_EXCLUDED
    }
    return merge_intervals((point, point) for point in points)


def generate_components(ranges: list[tuple[int, int]]) -> bytes:
    return generate_tables_intervals(
        {"CANDIDATES_EMOJI": ranges},
        "Unicode Emoji 18.0, characters of emoji-test.txt",
        "without ASCII 0..9, # and *; not the full Extended_Pictographic nor UAX #29",
    )


def summary_properties(groups: dict[str, Any]) -> dict[str, Any]:
    return {
        object_name: {
            "intervalos": len(ranges),
            "puntos": sum(end_point - startup_state + 1 for startup_state, end_point in ranges),
        }
        for object_name, ranges in groups.items()
    }


def build_value(root: Path) -> tuple[Any, dict[str, Any]]:
    source_items = read_sources(root)
    names = extract_names([source_items["es.xml"], source_items["es-derivados.xml"]])
    records = extract_sequences(source_items["emoji-test.txt"])
    pairs, states, without_tts = select_catalog(names, records)
    summary = summary_statistics(names, records, pairs, states, without_tts)
    properties = extract_properties(source_items["GraphemeBreakProperty.txt"])
    groups = group_properties(properties)
    candidates = candidates_emoji(records)
    outputs = {
        CATALOG: generate_rust(pairs, summary),
        PROPERTIES: generate_properties(groups),
        COMPONENTS: generate_components(candidates),
    }
    return outputs, {
        **summary,
        "propiedades_gcb": summary_properties(groups),
        "componentes_emoji": summary_properties({"CANDIDATES_EMOJI": candidates}),
    }


def execute(call_arguments: argparse.Namespace | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--raiz", type=Path, default=Path(__file__).resolve().parents[1], dest="root"
    )
    operation_mode = parser.add_mutually_exclusive_group()
    operation_mode.add_argument(
        "--comprobar",
        action="store_true",
        help="Compare the three outputs without writing (default)",
        dest="inspect_state",
    )
    operation_mode.add_argument(
        "--escribir",
        action="store_true",
        help="Replace the three outputs",
        dest="author",
    )
    options = parser.parse_args(call_arguments)
    outputs, summary = build_value(options.root)
    if options.author:
        replace_together({options.root / p: data for p, data in outputs.items()}, MAXIMUM_OUTPUT)
    else:
        for file_path, contents_value in outputs.items():
            require(
                read_plain(options.root / file_path, MAXIMUM_OUTPUT) == contents_value,
                f"Out of date: {file_path}; generate it again with --escribir",
            )
    print(json.dumps(summary, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(execute())
    except (
        ErrorCatalog,
        OSError,
        ValueError,
        KeyError,
        ET.ParseError,
        subprocess.CalledProcessError,
    ) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
