#!/usr/bin/env python3
"""Trap tree and guarantees of the ratchet. It builds no Rust code."""

import copy
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

import comun
import frozen_list


def violation(measure: int = 60) -> dict[str, Any]:
    return {
        "regla": "lineas_funcion",
        "archivo": "crates/ejemplo/src/lib.rs",
        "sujeto": "::ejemplo@1",
        "medida": measure,
        "tope": 50,
        "linea": 1,
    }


def content(entries: list[Any]) -> dict[str, Any]:
    return {
        "protocolo": comun.PROTOCOL,
        "reglas": comun.LIMITS,
        "configuracion": comun.CONFIGURATION,
        "entradas": entries,
    }


class Ratchet(unittest.TestCase):
    def test_new_debt_growth_what_is_gone_and_a_moved_line(self) -> None:
        item = violation()
        identity = comun.identity_of(item)
        self.assertEqual(comun.compare({identity: item}, content([item])), [])
        moved = dict(item, linea=80)
        self.assertEqual(comun.compare({identity: moved}, content([item])), [])
        self.assertEqual(comun.compare({identity: item}, content([]))[0][0], "nuevo")
        self.assertEqual(comun.compare({identity: violation(61)}, content([item]))[0][0], "crecio")
        self.assertEqual(comun.compare({}, content([item]))[0][0], "obsoleto")

    def test_a_mode_does_not_hide_what_is_gone_of_its_rule(self) -> None:
        item = violation()
        self.assertEqual(comun.compare({}, content([item]), "duplicacion"), [])
        self.assertEqual(comun.compare({}, content([item]), "topes")[0][0], "obsoleto")

    def test_shrinking_adds_and_raises_nothing_and_keeps_the_reason(self) -> None:
        item = dict(
            violation(),
            excepcion=True,
            motivo="Stable external contract",
            decision="docs/decisiones/x.md",
        )
        original = content([item])
        new = dict(violation(55), sujeto="::nueva@1")
        with (
            patch.object(frozen_list, "load", return_value=copy.deepcopy(original)),
            patch.object(
                frozen_list,
                "analyze",
                return_value={comun.identity_of(item): violation(61), comun.identity_of(new): new},
            ),
            patch.object(frozen_list, "current_sources", return_value=[]),
            patch.object(frozen_list, "save") as save,
        ):
            frozen_list.shrink(Path("/tmp"))  # noqa: S108 # only a name, nothing is written there
        self.assertEqual(save.call_args.args[1]["entradas"], [item])

    # A corrected entry leaves the list, and a smaller one keeps only what is left.
    def test_shrinking_takes_out_what_is_corrected_and_lowers_the_rest(self) -> None:
        original = violation()
        gone = dict(violation(), sujeto="::otro@1")
        new = dict(violation(55), sujeto="::nueva@1")
        with (
            patch.object(frozen_list, "load", return_value=content([original, gone])),
            patch.object(
                frozen_list,
                "analyze",
                return_value={
                    comun.identity_of(original): dict(original, medida=55),
                    comun.identity_of(new): new,
                },
            ),
            patch.object(frozen_list, "current_sources", return_value=[]),
            patch.object(frozen_list, "save") as save,
        ):
            frozen_list.shrink(Path("/tmp"))  # noqa: S108 # only a name, nothing is written there
        self.assertEqual(save.call_args.args[1]["entradas"], [dict(original, medida=55)])

    # What the limits measure, and what counts as productive code.
    def test_the_scope_of_the_paths(self) -> None:
        self.assertFalse(comun.is_measured("crates/infrastructure_atspi/src/generated/a.rs"))
        self.assertFalse(comun.is_measured("docs/mediciones/a.rs"))
        self.assertTrue(comun.is_measured("crates/domain/src/lib.rs"))
        productive = {
            "crates/domain/src/lib.rs": True,
            "crates/domain/src/protests.rs": True,
            "crates/domain/tests/a.rs": False,
            "crates/domain/src/tests_a.rs": False,
            "crates/domain/src/a_tests.rs": False,
            "crates/end_to_end_tests/examples/a.rs": False,
            "crates/messages/src/a.rs": False,
        }
        for path, is_productive in productive.items():
            self.assertEqual(comun.source(path, "")["is_productive"], is_productive, path)

    def test_copies_are_found_without_their_text_in_the_identity(self) -> None:
        function = {
            "archivo": "a.rs",
            "sujeto": "::a",
            "linea": 1,
            "body": "dato_secreto " * 80,
            "tokens": 80,
        }
        self.assertEqual(comun.duplications([function]), [])
        copies = comun.duplications([function, dict(function, sujeto="::b")])
        self.assertEqual(len(copies), 2)
        self.assertEqual(copies[0]["medida"], 2)
        self.assertNotIn("dato_secreto", comun.identity_of(copies[0]))

    def test_head_does_not_have_new_files_or_changes(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            comun.git(root, "init", "-q")
            file = root / "crates/ejemplo/src/lib.rs"
            file.parent.mkdir(parents=True)
            file.write_text("fn anterior() {}")
            comun.git(root, "add", ".")
            comun.git(
                root,
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "First tree",
            )
            file.write_text("fn modificada() {}")
            file.with_name("nueva.rs").write_text("fn nueva() {}")
            previous_entries = comun.head_sources(root)
            self.assertEqual([f["code"] for f in previous_entries], ["fn anterior() {}"])
            self.assertEqual(len(comun.current_sources(root)), 2)
            # the list is frozen with the tree of HEAD, and says which one it was
            with patch.object(frozen_list, "analyze", return_value={}) as analyze:
                frozen_list.freeze(root)
            self.assertEqual(
                [source["code"] for source in analyze.call_args.args[1]], ["fn anterior() {}"]
            )
            saved = json.loads((root / comun.FROZEN).read_text())
            head = comun.git(root, "rev-parse", "HEAD").decode().strip()
            self.assertEqual(saved["origen_head"], head)

    def test_an_edit_of_the_list_by_hand_adds_and_raises_nothing(self) -> None:
        item = violation()
        previous_entries = {comun.identity_of(item): item}
        comun.validate_reduction(content([violation(55)]), previous_entries)
        with self.assertRaisesRegex(ValueError, "without an exception"):
            comun.validate_reduction(content([violation(61)]), previous_entries)
        another = dict(item, sujeto="::otra@1")
        with self.assertRaisesRegex(ValueError, "without an exception"):
            comun.validate_reduction(content([another]), previous_entries)
        comun.validate_reduction(content([dict(another, excepcion=True)]), previous_entries)

    # The reason of an exception stays while the exception does.
    def test_an_exception_does_not_become_plain_debt(self) -> None:
        item = dict(violation(), excepcion=True, motivo="x" * 20, decision="docs/decisiones/x.md")
        previous_entries = {comun.identity_of(item): item}
        for measure in (60, 55):
            with self.assertRaisesRegex(ValueError, "lost its reason"):
                comun.validate_reduction(content([violation(measure)]), previous_entries)
        comun.validate_reduction(content([item]), previous_entries)
        comun.validate_reduction(content([]), previous_entries)

    def test_an_exception_by_hand_needs_a_reason_and_a_decision(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for metadata, message in [
                ({}, "reason"),
                ({"motivo": "Change of a stable external contract"}, "decision"),
            ]:
                with self.subTest(metadata=metadata):
                    item = dict(violation(61), excepcion=True, **metadata)
                    comun.save(root, content([item]))
                    with self.assertRaisesRegex(ValueError, message):
                        comun.load(root)

    def test_without_the_detector_the_check_is_skipped_with_two(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            environment = dict(os.environ, CARGO_TARGET_DIR=folder, PYTHONDONTWRITEBYTECODE="1")
            command = [sys.executable, str(Path(__file__).with_name("verificar.py")), "--json"]
            process = subprocess.run(
                command, env=environment, text=True, capture_output=True, check=False
            )
            self.assertEqual(process.returncode, 2)
            result = json.loads(process.stdout)
            self.assertEqual(result["estado"], "skipped")
            self.assertIn("Missing", result["detalle"])

    def test_the_list_is_frozen_only_once(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            file = root / comun.FROZEN
            file.parent.mkdir(parents=True)
            file.write_text("{}")
            with self.assertRaisesRegex(ValueError, "already there"):
                frozen_list.freeze(root)

    def test_an_exception_without_a_reason_is_refused(self) -> None:
        arguments = type("Arguments", (), {"reason": "Shortcut"})()
        with self.assertRaisesRegex(ValueError, "reason"):
            frozen_list.accept_exception(Path("/tmp"), arguments)  # noqa: S108 # only a name, nothing is written there


class TrapTree(unittest.TestCase):
    def analyze(self, code: Path | str, is_productive: bool = True) -> list[Any]:
        root = comun.repository_root()
        return list(
            comun.analyze(
                root,
                [dict(comun.source("crates/trampa/src/lib.rs", code), is_productive=is_productive)],
            ).values()
        )

    def rules_of(self, code: str, is_productive: bool = True) -> set[str]:
        return {item["regla"] for item in self.analyze(code, is_productive)}

    def test_every_measure_goes_off_in_the_trap_tree(self) -> None:
        parameters = ", ".join(f"p{i}: usize" for i in range(8))
        body = "\n".join("    let dato = 1;" for _ in range(52))
        decisions = "\n".join("    if true {}" for _ in range(11))
        methods = "\n".join(f"pub fn m{i}() {{}}" for i in range(11))
        code = (
            f"struct TrampaManager;\nimpl TrampaManager {{\n{methods}\n}}\n"
            f"fn nuevo({parameters}) {{\n{body}\n{decisions}\n}}\n" + "\n" * 401
        )
        expected = set(comun.LIMITS) - {"duplicacion"}
        self.assertEqual(self.rules_of(code), expected)

    def test_the_tests_are_only_left_out_of_the_length_of_a_file(self) -> None:
        code = "#[cfg(test)]\nmod pruebas {\n" + "\n" * 450 + "}\n"
        rules = self.rules_of(code)
        self.assertNotIn("lineas_archivo", rules)

    def test_the_inner_test_attribute_only_leaves_out_the_length_of_the_file(self) -> None:
        body = "\n".join("let dato = 1;" for _ in range(52))
        code = "#![cfg(test)]\nfn ejemploManager() {\n" + body + "\n}\n" + "\n" * 401
        rules = self.rules_of(code)
        self.assertNotIn("lineas_archivo", rules)
        self.assertTrue({"lineas_funcion", "glosario"} <= rules)

    def test_the_inner_test_attribute_is_not_taken_from_comments_or_literals(self) -> None:
        variants = [
            "// #![cfg(test)]\n",
            "#![cfg(not(test))]\n",
            '#![cfg(any(test, feature = "opcional"))]\n',
            'const DATO: &str = "#![cfg(test)]";\n',
        ]
        for prefix in variants:
            with self.subTest(prefix=prefix):
                self.assertIn("lineas_archivo", self.rules_of(prefix + "\n" * 401))

    def test_the_name_of_a_file_does_not_make_it_a_test(self) -> None:
        source = comun.source("crates/ejemplo/src/pruebas.rs", "\n" * 401)
        self.assertTrue(source["is_productive"])
        current = comun.analyze(comun.repository_root(), [source])
        self.assertIn("lineas_archivo", {item["regla"] for item in current.values()})

    def test_literals_comments_imports_and_an_external_contract_are_not_declarations(self) -> None:
        code = (
            "use externo::Service;\n"
            "impl Service for Tipo { fn Service() {} }\n"
            'fn breve() { let dato = "if match while fn Manager"; /* if */ }'
        )
        self.assertEqual(self.rules_of(code), set())

    def test_aliases_and_unions_are_own_names_too(self) -> None:
        code = "use externo::OtherHelper;\ntype FileManager = u32;\nunion DataHelper { x: u32 }\n"
        found = [item for item in self.analyze(code) if item["regla"] == "glosario"]
        self.assertEqual(len(found), 2, found)

    def test_functions_of_a_trait_and_closures_are_measured(self) -> None:
        parameters = ", ".join(f"p{i}: usize" for i in range(6))
        code = f"trait Puerto {{ fn ejemplo({parameters}) {{}} }}"
        self.assertIn("parametros", self.rules_of(code))
        closure = "|a,b,c,d,e,f| { if true {} }"
        self.assertIn("parametros", self.rules_of(f"fn breve() {{ let cierre = {closure}; }}"))

    def test_the_input_refuses_wrong_missing_and_unknown_fields(self) -> None:
        source = comun.source("crates/trampa/src/lib.rs", "fn breve() {}")
        variants = [
            dict(source, is_productive="si"),
            dict(source, glosario=[5]),
            dict(source, unknown=True),
        ]
        for field in ("file_path", "code", "is_productive", "glosario"):
            incomplete = dict(source)
            incomplete.pop(field)
            variants.append(incomplete)
        for invalid in variants:
            with self.subTest(source=invalid):
                process = subprocess.run(
                    [str(comun.detector_path(comun.repository_root()))],
                    input=json.dumps([invalid]),
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(process.returncode, 1)
                self.assertEqual(process.stdout, "")
                self.assertIn("error:", process.stderr)

    def test_async_blocks_and_signatures_without_a_body_are_measured(self) -> None:
        decisions = "\n".join("if true {}" for _ in range(11))
        code = f"fn ejemplo() {{ let futuro = async {{\n{decisions}\n}}; }}"
        self.assertIn("complejidad", self.rules_of(code))
        parameters = ", ".join(f"p{i}: usize" for i in range(6))
        self.assertIn("parametros", self.rules_of(f"trait Puerto {{ fn ejemplo({parameters}); }}"))

    def test_a_long_string_is_only_one_token(self) -> None:
        literal = "palabra " * 200
        body = f'let texto = "{literal}";'
        code = f"fn primera() {{ {body} }} fn segunda() {{ {body} }}"
        self.assertNotIn("duplicacion", self.rules_of(code))

    def test_duplication_looks_at_the_tokens_without_comments_or_spaces(self) -> None:
        body = "\n".join(f"let dato{i} = {i};" for i in range(25))
        code = f"fn primera() {{ {body} }}\nfn segunda() {{ /* ruido */ {body} }}"
        self.assertIn("duplicacion", self.rules_of(code))

    def test_wrong_syntax_does_not_pass_for_an_empty_file(self) -> None:
        with self.assertRaises(ValueError):
            self.analyze("fn incompleta(")

    def test_match_booleans_and_try_count_as_decisions(self) -> None:
        decisions = "\n".join("let dato = a && b || c;" for _ in range(5))
        code = f"fn ejemplo() {{\n{decisions}\n}} // fin de ejemplo"
        self.assertIn("complejidad", self.rules_of(code))
        self.assertNotIn("complejidad", self.rules_of('fn breve() { let x = "&& || ? if match"; }'))

    # Ten decisions fit, and one more of any kind does not.
    def test_each_decision_counts_at_the_limit(self) -> None:
        def with_match(arms: int, guard: str = "") -> str:
            cases = "".join(f"{n} => {{}}, " for n in range(arms - 1))
            return f"fn ejemplo(x: u8) {{ match x {{ {cases} _ {guard} => {{}} }} }}"

        def with_error(times: int) -> str:
            return f"fn ejemplo() -> Option<()> {{ {'dato()?; ' * times} None }}"

        for code, is_told in (
            (with_error(9), False),
            (with_error(10), True),
            (with_match(10), False),
            (with_match(11), True),
            (with_match(10, "if x > 1"), True),
        ):
            with self.subTest(code=code):
                self.assertEqual("complejidad" in self.rules_of(code), is_told)

    def test_the_public_methods_of_every_impl_are_added_up(self) -> None:
        first = "\n".join(f"pub fn a{i}() {{}}" for i in range(6))
        second = "\n".join(f"pub fn b{i}() {{}}" for i in range(5))
        code = f"struct Tipo;\nimpl Tipo {{\n{first}\n}}\nimpl Tipo {{\n{second}\n}}"
        self.assertIn("metodos_publicos", self.rules_of(code))


if __name__ == "__main__":
    if not comun.detector_path(comun.repository_root()).is_file():
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(Ratchet)
        result = unittest.TextTestRunner().run(suite)
        print("standard: the test of the trap tree was skipped, because the detector is not built")
        sys.exit(2 if result.wasSuccessful() else 1)
    unittest.main()
