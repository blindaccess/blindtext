#!/usr/bin/env python3
"""Tests of the oracle with small CLDR sources and a small corpus of its own."""

import hashlib
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

FILE_PATH = Path(__file__).with_name("check-emojis.py")
SPECIFICATION = importlib.util.spec_from_file_location("comprobar_emojis", FILE_PATH)
CHECKER = importlib.util.module_from_spec(SPECIFICATION)
sys.modules[SPECIFICATION.name] = CHECKER
SPECIFICATION.loader.exec_module(CHECKER)


def create_sources_fixture() -> dict[str, Any]:
    return {
        "es.xml": (
            '<ldml><identity><language type="es"/></identity><annotations>'
            '<annotation cp="😀" type="tts">cara feliz</annotation>'
            '<annotation cp="❤️" type="tts">corazón</annotation>'
            '<annotation cp="[" type="tts">corchete de apertura</annotation>'
            "</annotations></ldml>\n"
        ).encode(),
        "es-derivados.xml": (
            b'<ldml><identity><language type="es"/></identity><annotations></annotations></ldml>\n'
        ),
        "LICENSE-UNICODE": b"SPDX-License-Identifier: Unicode-3.0\n",
        "emoji-test.txt": (
            "# Emoji Keyboard/Display Test Data for UTS #51\n"
            "# Version: 18.0\n"
            "1F600 ; fully-qualified # 😀 face\n"
            "2764 FE0F ; fully-qualified # ❤️ heart\n"
            "2764 ; unqualified # ❤ heart\n"
        ).encode(),
    }


def write_sources_fixture(root: Path, source_items: dict[str, bytes]) -> dict[Any, Any]:
    entries = {}
    for object_name, contents_value in source_items.items():
        file_path = Path("recursos/unicode") / object_name
        destination = root / file_path
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(contents_value)
        entries[object_name] = {
            "ruta": str(file_path),
            "sha256": hashlib.sha256(contents_value).hexdigest(),
            "bytes": len(contents_value),
        }
    return entries


def write_manifest_fixture(root: Path, entries: dict[Any, Any]) -> None:
    manifest = {
        "version_cldr": "49",
        "version_emoji": "18.0",
        "idioma": "es",
        "licencia": "Unicode-3.0",
        "fuentes": entries,
    }
    file_path = root / CHECKER.NAME_MANIFEST
    file_path.parent.mkdir(parents=True, exist_ok=True)
    file_path.write_text(json.dumps(manifest), encoding="utf-8")


class EmojiCheckerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="blindtext-oraculo-emojis-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        source_items = create_sources_fixture()
        entries = write_sources_fixture(self.root, source_items)
        write_manifest_fixture(self.root, entries)
        self.records, self.names = CHECKER.load_corpus(
            self.root, require_fingerprints_official=False
        )
        self.line_count = [
            "BT_EMOJI\t1F600\tfully-qualified\tcara feliz\tcara feliz",
            "BT_EMOJI\t2764 FE0F\tfully-qualified\tcorazón\tcorazón",
            "BT_EMOJI\t2764\tunqualified\tcorazón\tcorazón",
        ]

    def trace(self, line_count: list[str] | None = None, counter: int = 3) -> bytes:
        line_count = self.line_count if line_count is None else line_count
        close_out = f"BT_EMOJI_DONE registros={counter}"
        return ("\n".join([*line_count, close_out]) + "\n").encode()

    def test_accepts_records_exact_and_removes_vs16_only_for_tts(self) -> None:
        report = CHECKER.check_trace(self.trace(), self.records, self.names)
        self.assertEqual(report["registros"], 3)
        self.assertEqual(report["por_estado"]["fully-qualified"], 2)
        self.assertEqual(report["por_estado"]["unqualified"], 1)
        self.assertEqual(report["faltantes"], [])

    def test_preserves_literal_opening_bracket_cp(self) -> None:
        self.assertEqual(self.names["["], "corchete de apertura")

    def test_rejects_record_duplicate_and_omitted(self) -> None:
        for line_count in (self.line_count[:2] + [self.line_count[0]], self.line_count[:2]):
            with self.subTest(line_count=line_count), self.assertRaises(CHECKER.ErrorCheck):
                CHECKER.check_trace(
                    self.trace(line_count, len(line_count)), self.records, self.names
                )

    def test_rejects_state_modified(self) -> None:
        line_count = self.line_count.copy()
        line_count[0] = line_count[0].replace("fully-qualified", "unqualified")
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "state"):
            CHECKER.check_trace(self.trace(line_count), self.records, self.names)

    def test_rejects_code_vs16_omitted(self) -> None:
        line_count = self.line_count.copy()
        line_count[1] = line_count[1].replace("2764 FE0F", "2764")
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "code"):
            CHECKER.check_trace(self.trace(line_count), self.records, self.names)

    def test_rejects_name_or_output_normalized_incorrect(self) -> None:
        for item_index, data_field, input_value in (
            (0, 3, "invented emoji"),
            (1, 4, "corazón rojo"),
        ):
            with self.subTest(data_field=data_field):
                line_count = self.line_count.copy()
                data_fields = line_count[item_index].split("\t")
                data_fields[data_field] = input_value
                line_count[item_index] = "\t".join(data_fields)
                spoken_text = "\n".join([*line_count, "BT_EMOJI_DONE registros=3", ""])
                with self.assertRaises(CHECKER.ErrorCheck):
                    CHECKER.check_trace(spoken_text.encode(), self.records, self.names)

    def test_rejects_shutdown_premature_and_data_after_of_shutdown(self) -> None:
        shutdown_bad = self.trace(counter=2)
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "count"):
            CHECKER.check_trace(shutdown_bad, self.records, self.names)
        extra = self.trace() + b"BT_EMOJI\t1F600\tfully-qualified\tx\tx\n"
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "number of lines"):
            CHECKER.check_trace(extra, self.records, self.names)

    # The trace has one kind of line end, and a carriage return is not one of them.
    def test_rejects_carriage_returns(self) -> None:
        trace = self.trace()
        CHECKER.check_trace(trace, self.records, self.names)
        for ending in (b"\r", b"\r\n"):
            with (
                self.subTest(ending=ending),
                self.assertRaisesRegex(CHECKER.ErrorCheck, "carriage return"),
            ):
                CHECKER.check_trace(trace.replace(b"\n", ending), self.records, self.names)

    # Python takes these for the end of a line, and who reads the trace does not.
    def test_rejects_other_separators(self) -> None:
        text = self.trace().decode()
        for broken in (
            *(text.replace("\n", other) for other in ("\v", "\f", "\x85", "\u2028")),
            *(text.replace("\n", other, 1) for other in ("\v", "\u2028")),
            text.removesuffix("\n"),
        ):
            with self.subTest(broken=broken[-20:]), self.assertRaises(CHECKER.ErrorCheck):
                CHECKER.check_trace(broken.encode(), self.records, self.names)

    def test_rejects_trace_malformed(self) -> None:
        line_count = self.line_count.copy()
        line_count[0] = line_count[0].replace("\t", " ", 1)
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "protocol"):
            CHECKER.check_trace(self.trace(line_count), self.records, self.names)

    def test_rejects_source_with_hash_altered(self) -> None:
        file_path = self.root / "recursos/unicode/es.xml"
        file_path.write_bytes(file_path.read_bytes().replace(b"cara feliz", b"cara nueva"))
        with self.assertRaisesRegex(CHECKER.ErrorCheck, "changed hash"):
            CHECKER.load_corpus(self.root, require_fingerprints_official=False)


if __name__ == "__main__":
    unittest.main()
