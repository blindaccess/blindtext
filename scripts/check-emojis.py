#!/usr/bin/env python3
"""Independent oracle for the protocol of the reader of emojis."""

import argparse
import hashlib
import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

LIMIT_FILE = 16 * 1024 * 1024
STATES = {"fully-qualified", "minimally-qualified", "unqualified", "component"}
VERSION_EMOJI = "18.0"
VERSION_CLDR = "49"
COUNTS_OFFICIAL = {
    "fully-qualified": 3963,
    "minimally-qualified": 1029,
    "unqualified": 243,
    "component": 9,
}
NAME_MANIFEST = "recursos/unicode/procedencia-emojis.json"
COMMIT_CLDR = "96e54b273d2da4ec6fbad350ba19ff23fa24a588"
HASHES_OFFICIAL = {
    "es.xml": "af090fb0b18517b5692a710e74ff52dcbffe1c18ff5de54e35d8e5f3ba97edd7",
    "es-derivados.xml": "f436e202a35e123c53afce849662bb6ac8b14bc4225a378394cc00502c5c4aa8",
    "LICENSE-UNICODE": "65eb33419e22a297550a811b5b535f5e532f9a7e0114b516c0ea18afd53c3804",
    "emoji-test.txt": "8f3735cda1f92a779d78af67cf86066bb1f07143dc22f2ac29394d9bc57ab21a",
}


class ErrorCheck(Exception):
    """An error of a source, of the corpus or of the protocol, in plain words."""


def load_json(file_path: Path) -> dict[str, Any]:
    try:
        return json.loads(consume_bytes(file_path).decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ErrorCheck(f"invalid JSON: {file_path}") from error


def consume_bytes(file_path: Path) -> bytes:
    try:
        with file_path.open("rb") as file_item:
            contents_value = file_item.read(LIMIT_FILE + 1)
        if len(contents_value) > LIMIT_FILE:
            raise ErrorCheck(f"file larger than 16 MiB: {file_path}")
        return contents_value
    except OSError as error:
        raise ErrorCheck(f"could not read {file_path}") from error


def path_safe(root: Path, path_relative: str) -> Path:
    file_path = (root / path_relative).resolve()
    if not file_path.is_relative_to(root.resolve()):
        raise ErrorCheck("the manifest has a path outside the root")
    return file_path


def verify_source(root: Path, manifest: dict[Any, Any], keycode: str) -> bytes:
    try:
        data_record = manifest["fuentes"][keycode]
        file_path = path_safe(root, data_record["ruta"])
        contents_value = consume_bytes(file_path)
        hash_real = hashlib.sha256(contents_value).hexdigest()
        if hash_real != data_record["sha256"]:
            raise ErrorCheck(f"changed hash: {keycode}")
        if len(contents_value) != data_record["bytes"]:
            raise ErrorCheck(f"changed size: {keycode}")
        return contents_value
    except (KeyError, TypeError, OSError) as error:
        raise ErrorCheck(f"incomplete manifest for {keycode}") from error


def extract_names(contents_xml: tuple[Any, Any]) -> dict[Any, Any]:
    names = {}
    for contents_value in contents_xml:
        try:
            root = ET.fromstring(contents_value)  # noqa: S314 # a file of this repository
        except ET.ParseError as error:
            raise ErrorCheck("invalid CLDR XML") from error
        language = root.find("./identity/language[@type='es']")
        if language is None:
            raise ErrorCheck("the CLDR XML is not of the Spanish locale")
        for element in root.findall("./annotations/annotation[@type='tts']"):
            sequence_chain = element.get("cp", "")
            object_name = (element.text or "").strip()
            if (
                not sequence_chain
                or not object_name
                or (sequence_chain.startswith("[") and sequence_chain != "[")
            ):
                continue
            keycode = sequence_chain.replace("\ufe0f", "")
            previous = names.get(keycode)
            if previous is not None and previous != object_name:
                raise ErrorCheck("the CLDR TTS names contradict each other")
            names[keycode] = object_name
    return names


def extract_records(contents_value: bytes) -> list[Any]:
    try:
        spoken_text = contents_value.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ErrorCheck("emoji-test.txt is not UTF-8") from error
    versions = [
        text_line
        for text_line in spoken_text.splitlines()
        if text_line.strip().startswith("# Version:")
    ]
    if versions != [f"# Version: {VERSION_EMOJI}"]:
        raise ErrorCheck("emoji-test.txt does not declare Emoji 18.0")
    records = []
    seen_items = set()
    for number, text_line in enumerate(spoken_text.splitlines(), start=1):
        data = text_line.split("#", 1)[0].strip()
        if not data:
            continue
        parts = data.split(";")
        if len(parts) != 2:
            raise ErrorCheck(f"malformed record in emoji-test.txt:{number}")
        words = parts[0].split()
        current_status = parts[1].strip()
        if not words or current_status not in STATES:
            raise ErrorCheck(f"invalid record in emoji-test.txt:{number}")
        try:
            points = tuple(int(lexical_item, 16) for lexical_item in words)
            sequence_chain = "".join(chr(point) for point in points)
        except (ValueError, OverflowError) as error:
            raise ErrorCheck(f"invalid Unicode point in line {number}") from error
        if any(point > 0x10FFFF or 0xD800 <= point <= 0xDFFF for point in points):
            raise ErrorCheck(f"invalid Unicode point in line {number}")
        if points in seen_items:
            raise ErrorCheck("repeated sequence in emoji-test.txt")
        seen_items.add(points)
        records.append((points, sequence_chain, current_status))
    return records


# Checks that the manifest says where the sources come from and under which license.
def check_manifest(manifest: object, require_fingerprints_official: bool) -> None:
    if not isinstance(manifest, dict):
        raise ErrorCheck("the manifest is not a JSON object")
    fixed = {
        "version_cldr": VERSION_CLDR,
        "version_emoji": VERSION_EMOJI,
        "idioma": "es",
        "licencia": "Unicode-3.0",
    }
    if any(manifest.get(name) != value for name, value in fixed.items()):
        raise ErrorCheck("the origin, the versions or the license are not pinned")
    if require_fingerprints_official and manifest.get("commit_cldr") != COMMIT_CLDR:
        raise ErrorCheck("the CLDR commit is not pinned")
    source_items = manifest.get("fuentes")
    if not isinstance(source_items, dict):
        raise ErrorCheck("the manifest has no table of sources")
    for keycode, hash_expected in HASHES_OFFICIAL.items() if require_fingerprints_official else ():
        data_record = source_items.get(keycode)
        if not isinstance(data_record, dict) or data_record.get("sha256") != hash_expected:
            raise ErrorCheck(f"the declared hash is not pinned: {keycode}")


def load_corpus(root: Path, require_fingerprints_official: bool = True) -> tuple[Any, Any]:
    manifest = load_json(path_safe(root, NAME_MANIFEST))
    check_manifest(manifest, require_fingerprints_official)
    xml_main = verify_source(root, manifest, "es.xml")
    xml_derived = verify_source(root, manifest, "es-derivados.xml")
    permit = verify_source(root, manifest, "LICENSE-UNICODE")
    if b"SPDX-License-Identifier: Unicode-3.0" not in permit:
        raise ErrorCheck("the SPDX notice of Unicode is missing")
    emoji_test = verify_source(root, manifest, "emoji-test.txt")
    names = extract_names((xml_main, xml_derived))
    records = extract_records(emoji_test)
    if any(sequence.replace("\ufe0f", "") not in names for _points, sequence, _state in records):
        raise ErrorCheck("a sequence has no official TTS name")
    return records, names


# Splits a line of the trace into its fields: codes, state, name and normalized text.
def fields_of_trace(text_line: str, item_index: int) -> tuple[tuple[int, ...], str, str, str]:
    data_fields = text_line.split("\t")
    if len(data_fields) != 5 or data_fields[0] != "BT_EMOJI":
        raise ErrorCheck(f"malformed protocol in line {item_index}")
    codes, current_status, object_name, normalized = data_fields[1:]
    try:
        points = tuple(int(lexical_item, 16) for lexical_item in codes.split())
    except ValueError as error:
        raise ErrorCheck(f"invalid codes in line {item_index}") from error
    return points, current_status, object_name, normalized


# The lines of the trace: one for each sequence, and the closing one.
def lines_of_trace(contents_value: bytes, quantity: int) -> list[str]:
    try:
        spoken_text = contents_value.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ErrorCheck("the trace is not UTF-8") from error
    if not spoken_text or "\r" in spoken_text:
        raise ErrorCheck("the trace is empty or has a carriage return")
    # Only LF ends a line here. Python also takes other characters for the end of one.
    *line_count, remainder = spoken_text.split("\n")
    if remainder:
        raise ErrorCheck("the last line of the trace has no end")
    if len(line_count) != quantity + 1:
        raise ErrorCheck("the number of lines is not that of the corpus")
    return line_count


def check_trace(contents_value: bytes, records: list[Any], names: dict[Any, Any]) -> dict[str, Any]:
    line_count = lines_of_trace(contents_value, len(records))
    per_state = {current_status: 0 for current_status in sorted(STATES)}
    seen_items = set()
    for item_index, (text_line, anticipated) in enumerate(zip(line_count[:-1], records), start=1):
        points, current_status, object_name, normalized = fields_of_trace(text_line, item_index)
        _points, sequence_chain, state_source = anticipated
        if points in seen_items:
            raise ErrorCheck(f"repeated sequence in line {item_index}")
        seen_items.add(points)
        if (points, current_status) != (_points, state_source):
            raise ErrorCheck(f"wrong order, code or state in line {item_index}")
        name_expected = names[sequence_chain.replace("\ufe0f", "")]
        if object_name != name_expected:
            raise ErrorCheck(f"wrong CLDR name in line {item_index}")
        if normalized != name_expected:
            raise ErrorCheck(f"wrong normalization in line {item_index}")
        per_state[current_status] += 1
    match_result = re.fullmatch(r"BT_EMOJI_DONE registros=(0|[1-9][0-9]*)", line_count[-1])
    if match_result is None or int(match_result.group(1)) != len(records):
        raise ErrorCheck("the closing line is missing, early or has a wrong count")
    return {"registros": len(records), "por_estado": per_state, "faltantes": []}


def require_corpus_complete(records: list[Any]) -> None:
    counts = {current_status: 0 for current_status in STATES}
    for _points, _sequence, current_status in records:
        counts[current_status] += 1
    if len(records) != 5244 or counts != COUNTS_OFFICIAL:
        raise ErrorCheck("the counts of the Emoji 18.0 corpus changed")


def execute(call_arguments: argparse.Namespace | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path, metavar="trace")
    parser.add_argument(
        "--raiz", type=Path, default=Path(__file__).resolve().parents[1], dest="root"
    )
    options = parser.parse_args(call_arguments)
    root = options.root.resolve()
    records, names = load_corpus(root)
    require_corpus_complete(records)
    report = check_trace(consume_bytes(options.trace), records, names)
    print(json.dumps(report, ensure_ascii=False, sort_keys=True))
    return 0


def main() -> int:
    try:
        return execute()
    except ErrorCheck as error:
        print(str(error), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
