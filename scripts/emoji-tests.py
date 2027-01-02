#!/usr/bin/env python3
"""Tests, without network, of the Spanish catalog and of its reproducible generation."""

import contextlib
import importlib.util
import io
import itertools
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from lib.script_tests import with_deadline

PATH_GENERATOR = Path(__file__).with_name("generate-emojis.py")
SPECIFICATION = importlib.util.spec_from_file_location("generar_emojis", PATH_GENERATOR)
GENERATOR = importlib.util.module_from_spec(SPECIFICATION)
sys.modules[SPECIFICATION.name] = GENERATOR
SPECIFICATION.loader.exec_module(GENERATOR)
ROOT = PATH_GENERATOR.resolve().parents[1]


def xml(annotations_list: str, language: str = "es") -> str:
    return (
        f'<ldml><identity><language type="{language}"/></identity>'
        f"<annotations>{annotations_list}</annotations></ldml>"
    )


def gcb(message_body: str) -> str:
    return (
        "# GraphemeBreakProperty-18.0.0.txt\n"
        "# © 2026 Unicode®, Inc.\n"
        "# For terms of use and license, see https://www.unicode.org/terms_of_use.html\n"
        + message_body
    )


def points(intervals: list[tuple[int, int]]) -> set[int]:
    return {
        point
        for startup_state, end_point in intervals
        for point in range(startup_state, end_point + 1)
    }


class TestsEmojis(unittest.TestCase):
    def copy_fixture(self) -> Path:
        temporary = tempfile.TemporaryDirectory(prefix="blindtext-emojis-test-")
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        shutil.copytree(ROOT / "recursos", root / "recursos")
        destination = root / GENERATOR.CATALOG
        destination.parent.mkdir(parents=True)
        shutil.copyfile(ROOT / GENERATOR.CATALOG, destination)
        shutil.copyfile(ROOT / GENERATOR.PROPERTIES, root / GENERATOR.PROPERTIES)
        shutil.copyfile(ROOT / GENERATOR.COMPONENTS, root / GENERATOR.COMPONENTS)
        return root

    def test_detects_hash_altered_although_size_no_changed(self) -> None:
        root = self.copy_fixture()
        file_path = root / GENERATOR.PATHS["es.xml"]
        data = file_path.read_bytes()
        file_path.write_bytes(data.replace(b"llave de apertura", b"clave de apertura", 1))
        self.assertEqual(len(data), file_path.stat().st_size)
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Invalid hash"):
            GENERATOR.read_sources(root)

    def test_detects_size_altered_and_versions_no_fixed(self) -> None:
        root = self.copy_fixture()
        file_path = root / GENERATOR.PATHS["emoji-test.txt"]
        file_path.write_bytes(file_path.read_bytes() + b"\n")
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Invalid size"):
            GENERATOR.read_sources(root)
        manifest = root / GENERATOR.PROVENANCE
        metadata = json.loads(manifest.read_text(encoding="utf-8"))
        metadata["version_cldr"] = "50"
        manifest.write_text(json.dumps(metadata), encoding="utf-8")
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "version_cldr"):
            GENERATOR.read_provenance(root)
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Emoji version"):
            GENERATOR.extract_sequences("# Version: 17.0\n1F600 ; fully-qualified")

    def test_rejects_conflict_between_explicit_and_derived_even_with_vs16(self) -> None:
        explicit_value = xml('<annotation cp="❤" type="tts">corazón rojo</annotation>')
        derived = xml('<annotation cp="❤️" type="tts">otro nombre</annotation>')
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "contradict"):
            GENERATOR.extract_names([explicit_value, derived])

    def test_fully_qualified_without_tts_fails_and_alias_without_tts_no_invents(self) -> None:
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "has no TTS"):
            GENERATOR.select_catalog({}, [("😀", "fully-qualified")])
        pairs, _, missing_items = GENERATOR.select_catalog({}, [("❤", "unqualified")])
        self.assertEqual(pairs, [])
        self.assertEqual(missing_items["unqualified"], 1)

    def test_preserves_variants_exact_sorts_utf8_and_deduplicates(self) -> None:
        names = {"❤": "corazón rojo", "😀": "cara sonriendo", "🚀": "cohete"}
        records = [
            ("😀", "fully-qualified"),
            ("❤️", "fully-qualified"),
            ("❤", "unqualified"),
            ("😀", "fully-qualified"),
        ]
        pairs, _, _ = GENERATOR.select_catalog(names, records)
        self.assertEqual(
            pairs, [("❤", "corazón rojo"), ("❤️", "corazón rojo"), ("😀", "cara sonriendo")]
        )
        self.assertEqual(
            [s for s, _ in pairs], sorted({s for s, _ in records}, key=lambda s: s.encode("utf-8"))
        )
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "another state"):
            GENERATOR.select_catalog(names, [("😀", "component"), ("😀", "fully-qualified")])

    def test_only_extracts_tts_without_invent_inheritance_or_absence(self) -> None:
        spoken_text = xml(
            '<annotation cp="😀">palabras clave</annotation>'
            '<annotation cp="❤" type="tts">↑↑↑</annotation>'
            '<annotation cp="👍" type="tts">∅∅∅</annotation>'
            '<annotation cp="🥳" type="tts">cara de fiesta</annotation>'
        )
        self.assertEqual(GENERATOR.extract_names([spoken_text]), {"🥳": "cara de fiesta"})
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "language"):
            GENERATOR.extract_names([xml("", language="en")])

    def test_rejects_name_empty_control_and_key_without_content(self) -> None:
        for object_name in ["", "   ", "nombre\npartido", "nombre\u200eoculto"]:
            with (
                self.subTest(object_name=repr(object_name)),
                self.assertRaises(GENERATOR.ErrorCatalog),
            ):
                GENERATOR.incorporate_name({}, "😀", object_name)
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "control"):
            GENERATOR.incorporate_name({}, "\n", "control en clave")
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "no content"):
            GENERATOR.incorporate_name({}, "\ufe0f", "sin secuencia")

    def test_catalog_official_covers_sequences_and_names_spanish_real(self) -> None:
        source_items = GENERATOR.read_sources(ROOT)
        names = GENERATOR.extract_names([source_items["es.xml"], source_items["es-derivados.xml"]])
        records = GENERATOR.extract_sequences(source_items["emoji-test.txt"])
        pairs, states, missing_items = GENERATOR.select_catalog(names, records)
        catalog = dict(pairs)
        self.assertEqual(set(catalog), {sequence_chain for sequence_chain, _ in records})
        self.assertEqual(catalog["🏳️‍🌈"], "bandera del arcoíris")
        self.assertEqual(catalog["🇦🇷"], "Bandera: Argentina")
        self.assertEqual(catalog["👩‍💻"], "profesional de la tecnología mujer")
        summary = GENERATOR.summary_statistics(names, records, pairs, states, missing_items)
        self.assertEqual(summary["secuencias_catalogo"], 5244)
        self.assertEqual(summary["catalogo_por_estado"]["fully-qualified"], 3963)
        self.assertEqual(summary["max_secuencia_bytes"], 35)

    def test_check_default_no_mutates_and_write_is_explicit(self) -> None:
        root = self.copy_fixture()
        destination = root / GENERATOR.CATALOG
        original = destination.read_bytes()
        seal = destination.stat().st_mtime_ns
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(GENERATOR.execute(["--raiz", str(root)]), 0)
        self.assertEqual(destination.read_bytes(), original)
        self.assertEqual(destination.stat().st_mtime_ns, seal)
        destination.write_bytes(original + b"// out of date\n")
        changed = destination.read_bytes()
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Out of date"):
            GENERATOR.execute(["--comprobar", "--raiz", str(root)])
        self.assertEqual(destination.read_bytes(), changed)
        with contextlib.redirect_stdout(io.StringIO()):
            GENERATOR.execute(["--escribir", "--raiz", str(root)])
        self.assertEqual(destination.read_bytes(), original)

    def test_rejects_corrupt_property_disorder_and_overlap(self) -> None:
        cases = [
            ("0300 ; Extends", "GCB property"),
            ("0300..XYZ ; Extend", "Malformed"),
            ("0301 ; Extend\n0300 ; Extend", "not in order"),
            ("0300 ; Extend\n0300 ; Extend", "not in order"),
            ("0300 ; Extend\n0300 ; SpacingMark", "overlap"),
        ]
        for message_body, correspondence in cases:
            with (
                self.subTest(message_body=message_body),
                self.assertRaisesRegex(GENERATOR.ErrorCatalog, correspondence),
            ):
                GENERATOR.extract_properties(gcb(message_body))

    def test_validates_limits_version_and_notice_of_properties(self) -> None:
        for range_extent in ["110000", "10FFFE..110000", "0301..0300"]:
            with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "out of bounds"):
                GENERATOR.extract_properties(gcb(f"{range_extent} ; Extend"))
        properties = GENERATOR.extract_properties(gcb("0000 ; Control\n10FFFF ; Extend"))
        self.assertEqual(properties["Extend"], [(0x10FFFF, 0x10FFFF)])
        self.assertEqual(properties["Control"], [(0, 0)])
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "GCB version"):
            GENERATOR.extract_properties(gcb("").replace("18.0.0", "17.0.0"))
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Unicode notice"):
            GENERATOR.extract_properties(gcb("").replace("©", "copyright"))
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "GCB version"):
            GENERATOR.extract_properties("")

    def test_merges_only_adjacency_without_fill_gaps(self) -> None:
        ranges = [(0x0305, 0x0306), (0x0300, 0x0301), (0x0302, 0x0303)]
        merged = GENERATOR.merge_intervals(ranges)
        self.assertEqual(merged, [(0x0300, 0x0303), (0x0305, 0x0306)])
        self.assertEqual(points(merged), points(ranges))
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "overlap"):
            GENERATOR.merge_intervals([(0x0300, 0x0301), (0x0301, 0x0302)])

    def test_intervals_generated_match_with_the_properties_official(self) -> None:
        source_items = GENERATOR.read_sources(ROOT)
        properties = GENERATOR.extract_properties(source_items["GraphemeBreakProperty.txt"])
        groups = GENERATOR.group_properties(properties)
        for object_group, origins in GENERATOR.GROUPS_GCB.items():
            expected_values = set().union(*(points(properties[p]) for p in origins))
            self.assertEqual(points(groups[object_group]), expected_values)
            for previous, following in zip(groups[object_group], groups[object_group][1:]):
                self.assertLess(previous[1] + 1, following[0])
        self.assertIn(0x05C8, points(groups["EXTENSIONS"]))
        self.assertIn(0xE007F, points(groups["EXTENSIONS"]))
        self.assertIn(0x0600, points(groups["GRAPHEME_PREFIXES"]))
        self.assertTrue({0x000A, 0x000D}.issubset(points(groups["GRAPHEME_CONTROLS"])))
        self.assertNotIn(0x200D, points(groups["GRAPHEME_CONTROLS"]))

    def test_fixed_license_and_hash_of_the_source_gcb(self) -> None:
        metadata = GENERATOR.read_provenance(ROOT)
        source_object = metadata["fuentes"]["GraphemeBreakProperty.txt"]
        self.assertEqual(metadata["version_ucd"], "18.0.0")
        self.assertEqual(source_object["licencia"], "Unicode-3.0")
        self.assertEqual(source_object["bytes"], 100009)
        self.assertEqual(
            source_object["sha256"],
            "0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a",
        )
        root = self.copy_fixture()
        file_path = root / GENERATOR.PATHS["GraphemeBreakProperty.txt"]
        original = file_path.read_bytes()
        file_path.write_bytes(original.replace(b"18.0.0", b"17.0.0", 1))
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "Invalid hash"):
            GENERATOR.read_sources(root)
        manifest = root / GENERATOR.PROVENANCE
        metadata["fuentes"]["GraphemeBreakProperty.txt"]["licencia"] = "desconocida"
        manifest.write_text(json.dumps(metadata), encoding="utf-8")
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "GCB license"):
            GENERATOR.read_provenance(root)

    def test_check_detects_properties_altered_without_mutate_none_output(self) -> None:
        root = self.copy_fixture()
        catalog = root / GENERATOR.CATALOG
        properties = root / GENERATOR.PROPERTIES
        original = properties.read_bytes()
        original_catalog = catalog.read_bytes()
        seal_catalog = catalog.stat().st_mtime_ns
        properties.write_bytes(original + b"// alterado\n")
        changed = properties.read_bytes()
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "properties.rs"):
            GENERATOR.execute(["--raiz", str(root)])
        self.assertEqual(properties.read_bytes(), changed)
        self.assertEqual(catalog.read_bytes(), original_catalog)
        self.assertEqual(catalog.stat().st_mtime_ns, seal_catalog)
        with contextlib.redirect_stdout(io.StringIO()):
            GENERATOR.execute(["--escribir", "--raiz", str(root)])
        self.assertEqual(properties.read_bytes(), original)

    def test_candidates_cover_only_components_of_corpus_except_ascii_excluded(self) -> None:
        source_items = GENERATOR.read_sources(ROOT)
        records = GENERATOR.extract_sequences(source_items["emoji-test.txt"])
        ranges = GENERATOR.candidates_emoji(records)
        expected_values = {
            ord(c)
            for sequence_chain, _ in records
            for c in sequence_chain
            if c not in "0123456789#*"
        }
        self.assertEqual(points(ranges), expected_values)
        self.assertTrue(points(ranges).isdisjoint({ord(c) for c in "0123456789#*"}))
        for previous, following in itertools.pairwise(ranges):
            self.assertLess(previous[1] + 1, following[0])
        representative = {
            0x1F1E6,
            0x1F1FF,
            0x1F3FB,
            0x1F3FF,
            0xE0067,
            0xE007F,
            0x200D,
            0xFE0F,
            0x20E3,
        }
        self.assertTrue(representative.issubset(points(ranges)))
        self.assertNotIn(ord("A"), points(ranges))

    def test_components_derived_are_deterministic_and_manifested(self) -> None:
        records = [("1️⃣", "fully-qualified"), ("1️⃣", "fully-qualified"), ("🇦🇷", "fully-qualified")]
        anticipated = GENERATOR.candidates_emoji(records)
        self.assertEqual(GENERATOR.candidates_emoji(list(reversed(records))), anticipated)
        self.assertNotIn(ord("1"), points(anticipated))
        metadata = GENERATOR.read_provenance(ROOT)
        self.assertIn(GENERATOR.COMPONENTS, metadata["generacion"]["salidas"])
        source_items = GENERATOR.read_sources(ROOT)
        official = GENERATOR.extract_sequences(source_items["emoji-test.txt"])
        candidates = GENERATOR.candidates_emoji(official)
        summary = GENERATOR.summary_properties({"CANDIDATES_EMOJI": candidates})
        self.assertEqual(metadata["generacion"]["componentes_emoji"]["conteos"], summary)

    def test_check_detects_components_altered_and_write_restores_three_outputs(self) -> None:
        root = self.copy_fixture()
        routes = [root / p for p in [GENERATOR.CATALOG, GENERATOR.PROPERTIES, GENERATOR.COMPONENTS]]
        source_versions = [p.read_bytes() for p in routes]
        seals = [p.stat().st_mtime_ns for p in routes[:2]]
        routes[2].write_bytes(source_versions[2] + b"// alterado\n")
        changed = routes[2].read_bytes()
        with self.assertRaisesRegex(GENERATOR.ErrorCatalog, "component_parts.rs"):
            GENERATOR.execute(["--comprobar", "--raiz", str(root)])
        self.assertEqual([p.read_bytes() for p in routes], source_versions[:2] + [changed])
        self.assertEqual([p.stat().st_mtime_ns for p in routes[:2]], seals)
        with contextlib.redirect_stdout(io.StringIO()):
            GENERATOR.execute(["--escribir", "--raiz", str(root)])
        self.assertEqual([p.read_bytes() for p in routes], source_versions)

    # A link leads to a file of somebody else, and a failure half way leaves the tables of before.
    def test_the_outputs_change_together_or_not_at_all(self) -> None:
        root = self.copy_fixture()
        routes = [root / p for p in (GENERATOR.CATALOG, GENERATOR.PROPERTIES, GENERATOR.COMPONENTS)]
        for path in routes:
            path.write_bytes(b"// before\n")
        other = root / "other"
        other.write_text("mine")
        routes[1].unlink()
        routes[1].symlink_to(other)
        with self.assertRaises(OSError):
            GENERATOR.execute(["--escribir", "--raiz", str(root)])
        self.assertEqual((other.read_text(), routes[0].read_bytes()), ("mine", b"// before\n"))
        routes[1].unlink()
        routes[1].write_bytes(b"// before\n")
        replace = Path.replace

        def fail_on_the_third(new: Path, path: Path) -> Path:
            if path == routes[2]:
                raise OSError("full")
            return replace(new, path)

        with patch.object(Path, "replace", fail_on_the_third), self.assertRaises(OSError):
            GENERATOR.execute(["--escribir", "--raiz", str(root)])
        self.assertEqual([path.read_bytes() for path in routes], [b"// before\n"] * 3)
        # a pipe does not leave the check waiting
        routes[0].unlink()
        os.mkfifo(routes[0])
        with self.assertRaises(OSError):
            GENERATOR.execute(["--comprobar", "--raiz", str(root)])

    # Neither does a source that is a pipe, for any of the two generators.
    @with_deadline(60)
    def test_a_pipe_in_the_place_of_a_source_is_refused(self) -> None:
        sources = Path("recursos/unicode")
        for script, name in (
            ("generate-emojis.py", "emoji-18.0/emoji-test.txt"),
            ("generate-symbols.py", "cldr-49/es.xml"),
            ("generate-symbols.py", "emoji-18.0/emoji-test.txt"),
        ):
            with self.subTest(script=script, name=name), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                shutil.copytree(ROOT / sources, root / sources)
                (root / sources / name).unlink()
                os.mkfifo(root / sources / name)
                (root / "scripts").mkdir()
                for copied in (script, "plain_files.py"):
                    shutil.copy(ROOT / "scripts" / copied, root / "scripts")
                option = "--comprobar" if "emojis" in script else "--check"
                result = subprocess.run(
                    [sys.executable, "-B", str(root / "scripts" / script), option],
                    check=False,
                    capture_output=True,
                    text=True,
                    timeout=15,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("is not a file", result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
