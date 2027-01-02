#!/usr/bin/env python3
"""Checks local evidence against temporary Git trees, without compilers or a VM."""

import copy
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

SPECIFICATION = importlib.util.spec_from_file_location(
    "evidencia_linux", Path(__file__).with_name("linux_evidence.py")
)
EVIDENCE = importlib.util.module_from_spec(SPECIFICATION)
sys.modules[SPECIFICATION.name] = EVIDENCE
SPECIFICATION.loader.exec_module(EVIDENCE)


def summary() -> dict[str, Any]:
    return {
        "resultado": "ok",
        "total": 8,
        "pasaron": 8,
        "fallidas": 0,
        "salteadas": 0,
        "avisos": [],
        "pasos": [{"nombre": object_name, "estado": "ok"} for object_name in EVIDENCE.GATES],
    }


class EvidenceLinux(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.base = Path(self.temporary.name)
        self.root = self.base / "repositorio"
        self.root.mkdir()
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.source_object = self.author("crates/ejemplo/src/lib.rs", "fn ejemplo() {}\n")
        self.author("Cargo.lock", "root lock\n")
        self.destination = self.base / "evidencia.json"
        self.linux = patch.object(EVIDENCE.platform, "system", return_value="Linux")
        self.linux.start()
        self.addCleanup(self.linux.stop)

    def author(self, relative_value: str, spoken_text: str) -> Path:
        file_item = self.root / relative_value
        file_item.parent.mkdir(parents=True, exist_ok=True)
        file_item.write_text(spoken_text, encoding="utf-8")
        return file_item

    def emit(self) -> Path:
        return self.emit_to(self.destination, summary())

    # Emit with sources that did not change since they were noted.
    def emit_to(self, destination: Path, data: dict[str, Any]) -> Path:
        return EVIDENCE.emit(self.root, destination, data, EVIDENCE.manifest(self.root))

    # The steps that ran before a change did not see it.
    def test_a_source_that_changes_during_the_run_emits_nothing(self) -> None:
        noted = self.base / "before.json"
        self.assertEqual(EVIDENCE.note_sources(self.root, noted), 2)
        before = json.loads(noted.read_text())
        self.source_object.write_text("fn otro() {}\n")
        with self.assertRaisesRegex(ValueError, "0 added, 0 removed, 1 changed"):
            EVIDENCE.emit(self.root, self.destination, summary(), before)
        self.assertFalse(self.destination.exists())

    def test_emits_and_verifies_from_other_system(self) -> None:
        self.assertEqual(self.emit(), 2)
        with patch.object(EVIDENCE.platform, "system", return_value="Darwin"):
            self.assertEqual(EVIDENCE.verify_project(self.root, self.destination), 2)
        data = json.loads(self.destination.read_text())
        self.assertEqual(data["version"], 1)
        self.assertEqual(data["procedencia"]["sistema"], "Linux")
        self.assertIn("sin firma", data["procedencia"]["confianza"])

    # The thresholds and the expected outputs are part of what the run proved.
    def test_a_changed_baseline_asks_for_another_run(self) -> None:
        baselines = [self.author(name, "limit = 1\n") for name in sorted(EVIDENCE.BASELINES)]
        self.assertEqual(self.emit(), 4)
        self.author("docs/mediciones/2026-12-25/README.md", "a new report\n")
        self.assertEqual(EVIDENCE.verify_project(self.root, self.destination), 4)
        for baseline in baselines:
            baseline.write_text("limit = 9\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "1 changed"):
                EVIDENCE.verify_project(self.root, self.destination)
            baseline.write_text("limit = 1\n", encoding="utf-8")

    def test_packaging_data_changes_invalidate_evidence(self) -> None:
        unit = self.author("project_data/systemd/blindtext.service", "[Service]\n")
        self.assertEqual(self.emit(), 3)
        unit.write_text("[Service]\nType=simple\n")
        with self.assertRaisesRegex(ValueError, "1 changed"):
            EVIDENCE.verify_project(self.root, self.destination)

    def test_changes_even_comments_invalidate_evidence(self) -> None:
        self.emit()
        self.source_object.write_text("fn ejemplo() {} // comentario nuevo\n")
        with self.assertRaisesRegex(ValueError, "1 changed"):
            EVIDENCE.verify_project(self.root, self.destination)

    # The same text that can no longer run is another source.
    def test_a_lost_permission_to_run_invalidates_evidence(self) -> None:
        self.source_object.chmod(0o755)
        self.emit()
        self.source_object.chmod(0o644)
        with self.assertRaisesRegex(ValueError, "1 changed"):
            EVIDENCE.verify_project(self.root, self.destination)

    def test_sources_new_and_deleted_invalidate_evidence(self) -> None:
        self.emit()
        new_item = self.author("scripts/nuevo.py", 'print("test")\n')
        with self.assertRaisesRegex(ValueError, "1 added"):
            EVIDENCE.verify_project(self.root, self.destination)
        new_item.unlink()
        self.source_object.unlink()
        with self.assertRaisesRegex(ValueError, "1 removed"):
            EVIDENCE.verify_project(self.root, self.destination)

    def test_file_versioned_deleted_no_disappears_of_comparison(self) -> None:
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True)
        self.emit()
        self.source_object.unlink()
        with self.assertRaisesRegex(ValueError, "1 removed"):
            EVIDENCE.verify_project(self.root, self.destination)

    def test_scope_includes_locks_scripts_and_documents_and_excludes_targets(self) -> None:
        enclosed = [
            "scripts/linux_evidence.py",
            "scripts/sub/Cargo.lock",
            ".cargo/config.toml",
            "interfaces/protocolo.xml",
            "recursos/voz.bin",
            "docs/estandar/congelado.json",
            "docs/referencia/api.md",
            "docs/pruebas/regresion.md",
            "docs/decisiones/0029.md",
            "docs/GLOSARIO.md",
            "docs/arquitectura.md",
            "docs/decisiones.md",
            "README.md",
        ]
        left_out = [
            "crates/a/target/debug/a",
            "scripts/targets/a",
            "target/a",
            "scripts/__pycache__/a.pyc",
            "scripts/a.pyc",
            "docs/otros/nota.md",
            "docs/revisiones/reporte.json",
            "docs/mediciones/resumen.json",
        ]
        for file_path in enclosed + left_out:
            self.author(file_path, "contenido")
        source_items = EVIDENCE.manifest(self.root)
        self.assertTrue(set(enclosed) <= set(source_items))
        self.assertTrue(set(left_out).isdisjoint(source_items))
        self.assertFalse(any(file_path.startswith(".git/") for file_path in source_items))

    def test_summary_omitted_failed_skipped_or_with_gates_false_no_emits(self) -> None:
        variants = [
            {},
            dict(summary(), resultado="fallo", fallidas=1),
            dict(summary(), resultado="salteada", salteadas=1),
            dict(summary(), pasos=summary()["pasos"][:-1]),
            dict(summary(), pasos=summary()["pasos"][:-1] + [{"nombre": "falsa", "estado": "ok"}]),
            dict(summary(), total=True),
        ]
        no_approved = summary()
        no_approved["pasos"][0]["estado"] = "salteada"
        variants.append(no_approved)
        for data in variants:
            with self.subTest(data=data), self.assertRaises(ValueError):
                self.emit_to(self.destination, data)
            self.assertFalse(self.destination.exists())

    def test_no_emits_linux_from_macos(self) -> None:
        with (
            patch.object(EVIDENCE.platform, "system", return_value="Darwin"),
            self.assertRaises(EVIDENCE.Skipped),
        ):
            self.emit()
        self.assertFalse(self.destination.exists())

    def test_destination_within_of_scope_no_self_includes(self) -> None:
        for file_path in [
            "evidencia.json",
            "scripts/evidencia.json",
            "docs/estandar/evidencia.json",
        ]:
            with (
                self.subTest(file_path=file_path),
                self.assertRaisesRegex(ValueError, "manifest"),
            ):
                self.emit_to(self.root / file_path, summary())

    def test_file_existing_preserves_and_publication_no_overwrites_race(self) -> None:
        self.destination.write_text("ajeno")
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.emit()
        with self.assertRaisesRegex(ValueError, "already exists"):
            EVIDENCE.save_new(self.destination, {"nuevo": True})
        self.assertEqual(self.destination.read_text(), "ajeno")
        self.assertEqual(list(self.base.glob(".blindtext-evidencia-*")), [])

    # Somebody takes the name while the evidence is being written.
    def test_a_file_that_arrives_meanwhile_stays(self) -> None:
        with (
            patch.object(
                EVIDENCE.os, "fsync", side_effect=lambda _: self.destination.write_text("ajeno")
            ),
            self.assertRaisesRegex(ValueError, "already exists"),
        ):
            EVIDENCE.save_new(self.destination, {"nuevo": True})
        self.assertEqual(self.destination.read_text(), "ajeno")
        self.assertEqual(list(self.base.glob(".blindtext-evidencia-*")), [])

    def test_rejects_sources_symbolic_even_parents_or_links_broken(self) -> None:
        external_item = self.base / "externo.rs"
        external_item.write_text("dato ajeno")
        self.source_object.unlink()
        for destination in [external_item, self.base / "inexistente"]:
            self.source_object.symlink_to(destination)
            with self.assertRaisesRegex(ValueError, "without following links"):
                EVIDENCE.manifest(self.root)
            self.source_object.unlink()
        self.source_object.write_text("fn ejemplo() {}")
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True)
        self.source_object.unlink()
        self.source_object.parent.rmdir()
        self.source_object.parent.symlink_to(self.base / "ausente", target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "without following links"):
            EVIDENCE.manifest(self.root)

    def test_evidence_invalidates_rejects_schema_paths_hashes_and_provenance(self) -> None:
        self.emit()
        original = json.loads(self.destination.read_text())
        variants = []
        for data_field, input_value in [("version", 2), ("manifiesto", {}), ("procedencia", {})]:
            variants.append(dict(original, **{data_field: input_value}))
        for file_path, fingerprint in [
            ("/externo.rs", "a" * 64),
            ("crates/../a.rs", "b" * 64),
            ("crates/a.rs", "not-a-hash"),
            ("target/a", "a" * 64),
        ]:
            variants.append(dict(original, manifiesto={file_path: fingerprint}))
        another_item = copy.deepcopy(original)
        another_item["procedencia"]["sistema"] = "Darwin"
        variants.append(another_item)
        for data in variants:
            with self.subTest(data=data), self.assertRaises(ValueError):
                EVIDENCE.validate_document(data)

    def test_evidence_absent_and_cli_invalidates_have_codes_distinct(self) -> None:
        with self.assertRaises(EVIDENCE.Skipped):
            EVIDENCE.verify_project(self.root, self.destination)
        hyphen = Path(__file__).with_name("linux_evidence.py")
        absent = subprocess.run(
            [sys.executable, str(hyphen), "verificar", str(self.destination)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(absent.returncode, 2)
        self.destination.write_text("{not JSON}")
        invalidates = subprocess.run(
            [sys.executable, str(hyphen), "verificar", str(self.destination)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(invalidates.returncode, 1)

    def test_json_with_fields_repeated_rejects(self) -> None:
        self.destination.write_text('{"version":1,"version":1}')
        with self.assertRaisesRegex(ValueError, "repeated"):
            EVIDENCE.verify_project(self.root, self.destination)


@unittest.skipUnless(sys.platform == "linux", "only a run on Linux gives evidence")
class GateRun(unittest.TestCase):
    # Run the whole gate with substitute tools, where a late one can change a source.
    def run_gate(self, late: str, previous: str = "/previous") -> tuple[Any, bool]:
        with tempfile.TemporaryDirectory() as temporary:
            root, programs = Path(temporary) / "root", Path(temporary) / "bin"
            (root / "scripts/lib").mkdir(parents=True)
            programs.mkdir()
            here = Path(__file__).resolve().parent
            for name in ("verify_project.sh", "linux_evidence.py", "lib/output_result.sh"):
                shutil.copy(here / name, root / "scripts" / name)
            (root / "source.rs").write_text("before")
            for path, body in (
                (root / "scripts/latency-benchmark.sh", "exit 0"),
                (root / "scripts/install-daniela-tests.sh", "exit 0"),
                (programs / "cargo-audit", ""),
                (programs / "cargo-deny", ""),
                (programs / "cargo", f'[ "$1" != deny ] || {late}'),
                (
                    programs / "python3",
                    f"""case "$*" in
  *linux_evidence.py*) exec {sys.executable} "$@" ;;
esac""",
                ),
            ):
                path.write_text(f"#!/bin/sh\n{body}\n")
                path.chmod(0o755)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            evidence = Path(temporary) / "evidence.json"
            result = subprocess.run(
                ["bash", "scripts/verify_project.sh"],
                cwd=root,
                check=False,
                capture_output=True,
                text=True,
                timeout=60,
                env=os.environ
                | {
                    "PATH": f"{programs}:{os.environ['PATH']}",
                    "TMPDIR": temporary,
                    "CARGO_TARGET_DIR": temporary,
                    "BLINDTEXT_EMITIR_EVIDENCIA_LINUX": str(evidence),
                    "BLINDTEXT_PREVIOUS_READER": previous,
                },
            )
            return result, evidence.exists()

    def test_a_change_after_the_tests_fails_the_gate(self) -> None:
        result, emitted = self.run_gate(":")
        self.assertEqual((result.returncode, emitted), (0, True), result.stdout + result.stderr)
        result, emitted = self.run_gate("echo after > source.rs")
        self.assertEqual((result.returncode, emitted), (1, False), result.stdout + result.stderr)
        self.assertIn("evidence could not be published", result.stdout)

    # A speed that was not compared with the previous version leaves the run without evidence.
    def test_without_the_previous_reader_there_is_no_evidence(self) -> None:
        result, emitted = self.run_gate(":", previous="")
        self.assertEqual((result.returncode, emitted), (2, False), result.stdout + result.stderr)
        self.assertIn("skipped: latencia", result.stdout)


if __name__ == "__main__":
    unittest.main()
