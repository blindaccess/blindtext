import unittest
from contextlib import chdir
from pathlib import Path, PurePosixPath
from tempfile import TemporaryDirectory
from unittest.mock import patch

from aplicar import apply_edits, lexical_edits, plan
from cli_contracts import cli_spans, read_cli_contracts
from dbus_contracts import dbus_spans, keyboard_member_spans, read_dbus_contracts
from glossary import problems, read_glossary
from paths import (
    internal_path_references,
    internal_reference_spans,
    move_with_parent,
    path_map,
    path_spans,
)


class MigrationTests(unittest.TestCase):
    # Every stage reads it first.
    def test_the_bundled_glossary_can_be_used(self):
        self.assertEqual(list(problems(read_glossary())), [])

    def test_rust_renames_whole_identifiers_and_format_captures(self):
        source = b'''fn prueba(archivo: &str) {
    let archivo_nuevo = "El archivo contiene {archivo}";
    assert_eq!(format!("Archivo: {archivo} {{archivo}}"), archivo_nuevo);
}
#[error("No se pudo abrir {archivo}")]
struct Error { archivo: String }
'''
        expected = b'''fn prueba(file: &str) {
    let archivo_nuevo = "El archivo contiene {archivo}";
    assert_eq!(format!("Archivo: {file} {{archivo}}"), archivo_nuevo);
}
#[error("No se pudo abrir {file}")]
struct Error { file: String }
'''
        self.assertEqual(apply_edits(source, lexical_edits('rust', source, {'archivo': 'file'})), expected)

    def test_rust_path_selection_preserves_script_names_and_updates_references(self):
        files = {
            'crates/example/src/espera.rs': b'fn espera() {}',
            'scripts/espera.py': (
                b'espera = "crates/example/src/espera.rs"\n'
                b'print(espera)\n'
            ),
        }
        sources = tuple(map(PurePosixPath, files))
        glossary = {('espera', 'file'): 'waiting', ('espera', 'identifier'): 'waiting'}
        with TemporaryDirectory() as directory, chdir(directory):
            for name, content in files.items():
                path = Path(name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)
            with patch('aplicar.tracked_sources', return_value=sources), \
                    patch('aplicar.tracked_files', return_value=sources):
                changes = plan(glossary, 'paths', {'espera'}, rust_paths=True)
                restricted = plan(glossary, 'paths', {'espera'}, rust_paths=True,
                                  restricted_names={'espera': {Path('scripts/espera.py')}})
        self.assertEqual((restricted[0].destination.as_posix(), restricted[0].contents),
                         ('crates/example/src/waiting.rs', None))
        self.assertEqual(
            [(change.destination.as_posix(), change.contents) for change in changes],
            [
                ('crates/example/src/waiting.rs', b'fn waiting() {}'),
                ('scripts/espera.py', b'espera = "crates/example/src/waiting.rs"\nprint(espera)\n'),
            ],
        )

    def test_python_renames_expressions_without_touching_text(self):
        source = b'texto = "El texto"\nprint(f"Se lee el texto: {texto}")\n'
        expected = b'text = "El texto"\nprint(f"Se lee el texto: {text}")\n'
        self.assertEqual(apply_edits(source, lexical_edits('python', source, {'texto': 'text'})), expected)

    def test_rust_preserves_serde_key_and_updates_callable(self):
        source = b'#[serde(rename = "valor", default = "lector::valor")] valor: u8,'
        expected = b'#[serde(rename = "valor", default = "reader::value")] value: u8,'
        names = {'lector': 'reader', 'valor': 'value'}
        prefix = b'struct Config {'
        edits = lexical_edits('rust', prefix + source + b'}', names)
        self.assertEqual(apply_edits(prefix + source + b'}', edits), prefix + expected + b'}')

    def test_profile_reference_moves_without_replacing_diagnostic_text(self):
        path = PurePosixPath('scripts/verificar.sh')
        source = b'cargo build --profile medicion --locked\n'
        source += b'echo "medicion"\n"$destino/medicion/examples/check"\n'
        expected = b'cargo build --profile measurement --locked\n'
        expected += b'echo "medicion"\n"$destino/measurement/examples/check"\n'
        references = internal_path_references({'medicion': 'measurement'})[path]
        self.assertEqual(apply_edits(source, internal_reference_spans(path, source, references)), expected)
        self.assertEqual(list(internal_reference_spans(path, expected, references)), [])

    def test_cargo_manifest_moves_path_and_crate_names(self):
        manifest = PurePosixPath('crates/arranque/Cargo.toml')
        sources = [manifest, PurePosixPath('crates/mensajes/Cargo.toml')]
        glossary = {('mensajes', 'crate'): 'messages'}
        paths = path_map(sources, glossary)
        source = b'[dependencies]\nmensajes = { path = "../mensajes" }\n'
        expected = b'[dependencies]\nmessages = { path = "../messages" }\n'
        edits = list(lexical_edits('toml', source, {'mensajes': 'messages'}))
        edits += path_spans('toml', manifest, source, paths, {'mensajes': 'messages'})
        self.assertEqual(apply_edits(source, edits), expected)

    def test_declared_cargo_targets_follow_implicit_paths(self):
        manifest = PurePosixPath('crates/engine/Cargo.toml')
        sources = [
            manifest,
            manifest.parent / 'examples/salida/main.rs',
            manifest.parent / 'tests/inicio_fallido.rs',
        ]
        glossary = {('salida', 'directory'): 'output', ('inicio_fallido', 'file'): 'failed_start'}
        paths = path_map(sources, glossary)
        source = b'[[example]]\nname = "salida"\n[[test]]\nname = "inicio_fallido"\n'
        expected = b'[[example]]\nname = "output"\n[[test]]\nname = "failed_start"\n'
        self.assertEqual(apply_edits(source, path_spans('toml', manifest, source, paths, {})), expected)

    def test_dbus_renames_only_complete_project_names_in_literals(self):
        source = (
            b'let route = "/org/blindtext/Prueba";\n'
            b'let own = "org.blindtext.PruebaTeclado.Error";\n'
            b'let foreign = "org.a11y.atspi.Event.Object";\n'
            b'let other = "org.blindtext.PruebaTecladoOtro";\n'
        )
        expected = (
            b'let route = "/org/blindtext/Test";\n'
            b'let own = "org.blindtext.KeyboardTest.Error";\n'
            b'let foreign = "org.a11y.atspi.Event.Object";\n'
            b'let other = "org.blindtext.PruebaTecladoOtro";\n'
        )
        contracts = read_dbus_contracts()
        self.assertEqual(apply_edits(source, dbus_spans('rust', source, contracts)), expected)
        self.assertEqual(list(dbus_spans('rust', expected, contracts)), [])

    def test_keyboard_contract_changes_method_arguments_without_rewriting_logs(self):
        source = b"rpc_gtk('Preparar', maximo_ms=3000)\nprint('Preparar')\n"
        expected = b"rpc_gtk('Prepare', maximo_ms=3000)\nprint('Preparar')\n"
        path = PurePosixPath('scripts/sonda-dobletoque-kwin.py')
        self.assertEqual(apply_edits(source, keyboard_member_spans(source, path)), expected)

    def test_cli_contract_preserves_old_names_as_aliases(self):
        source = (
            b'#[derive(Subcommand)] enum Order { Lector }\n'
            b'#[derive(ValueEnum)] enum Affinity { Nucleo }\n'
            b'#[derive(Args)] struct Session { #[arg(long)] voz: String }\n'
        )
        names = read_cli_contracts()
        changed = apply_edits(source, cli_spans(source, names))
        self.assertIn(b'#[command(name = "reader", alias = "lector")]', changed)
        self.assertIn(b'#[value(name = "core", alias = "nucleo")]', changed)
        self.assertIn(b'#[arg(long = "voice", alias = "voz")]', changed)
        self.assertEqual(list(cli_spans(changed, names)), [])

    def test_renaming_reader_directory_preserves_command_aliases_and_arguments(self):
        command = PurePosixPath('crates/startup_layer/src/orden.rs')
        reader = command.parent / 'lector' / 'manual.rs'
        paths = path_map([command, reader], {('lector', 'directory'): 'screen_reader'})
        source = (
            b'#[command(name = "reader", alias = "lector")] struct Order;\n'
            b'fn test() { parse(&["blindtext", "lector"]); }\n'
            b'const MANUAL: &str = include_str!("lector/manual.rs");\n'
        )
        expected = source.replace(b'lector/manual.rs', b'screen_reader/manual.rs')
        self.assertEqual(apply_edits(source, path_spans('rust', command, source, paths, {})), expected)

    def test_cargo_shell_arguments_follow_crates_and_targets(self):
        script = PurePosixPath('scripts/build.sh')
        example = PurePosixPath('crates/arranque/examples/salida.rs')
        mapping = {('arranque', 'crate'): 'startup', ('salida', 'file'): 'output'}
        paths = path_map([script, example], mapping)
        source = b'nice cargo run --package=arranque --example "salida" -- -p arranque\n'
        expected = b'nice cargo run --package=startup --example "output" -- -p arranque\n'
        edits = path_spans('bash', script, source, paths, {'arranque': 'startup'})
        self.assertEqual(apply_edits(source, edits), expected)

    def test_architecture_references_follow_crates_and_preserve_layer_names(self):
        path = PurePosixPath('crates/pruebas_arquitectura/src/capas.rs')
        source = (
            b'const NAME: &str = "dominio";\n'
            b'fn nombre() -> &\'static str { "dominio" }\n'
            b'mod pruebas { const TEXT: &str = "dominio: la capa dominio"; }\n'
            b'mod tests { const REPORT: &str = "dominio: otra capa, salvo dominio"; }\n'
        )
        expected = (
            b'const NAME: &str = "domain";\n'
            b'fn nombre() -> &\'static str { "dominio" }\n'
            b'mod pruebas { const TEXT: &str = "domain: la capa dominio"; }\n'
            b'mod tests { const REPORT: &str = "domain: otra capa, salvo dominio"; }\n'
        )
        paths = path_map([path], {})
        edits = path_spans('rust', path, source, paths, {'dominio': 'domain'})
        self.assertEqual(apply_edits(source, edits), expected)

    def test_relative_document_paths_keep_their_existing_names(self):
        source_path = PurePosixPath('crates/mensajes/src/lector.rs')
        paths = path_map([source_path], {('mensajes', 'crate'): 'messages'})
        code = b'const DOCUMENT: &str = include_str!("../../../docs/pruebas/ayuda.md");'
        self.assertEqual(list(path_spans('rust', source_path, code, paths, {})), [])

    def test_non_code_assets_follow_a_moved_directory(self):
        source = PurePosixPath('datos/debian/instalar.sh')
        asset = PurePosixPath('datos/debian/LEEME.txt')
        paths = path_map([source], {('datos', 'directory'): 'project_data'})
        move_with_parent(paths, [source, asset])
        self.assertEqual(paths[asset], PurePosixPath('project_data/debian/LEEME.txt'))

    def test_collisions_and_reserved_words_are_rejected(self):
        glossary = {
            ('capa', 'identifier'): 'layer', ('layer', 'identifier'): 'layer',
            ('tipo', 'identifier'): 'type', ('capa', 'directory'): 'level',
        }
        self.assertEqual(len(list(problems(glossary))), 3)

    def test_python_keeps_cli_flags_and_json_keys(self):
        source = b"""import argparse
opciones = argparse.ArgumentParser()
opciones.add_argument('--salida-ruta', required=True)
opciones.add_argument('archivo')
datos = dict(salida=1)
self.ns = dict(salida=2)
exec(codigo, self.ns)
self.ns['salida']
self.ns.update(salida=3)
datos.update(salida=4)
getattr(modulo, 'salida')
patch('modulo.salida')
"""
        names = {'opciones': 'options', 'salida_ruta': 'output_path', 'archivo': 'file', 'salida': 'output', 'datos': 'data'}
        expected = b"""import argparse
options = argparse.ArgumentParser()
options.add_argument('--salida-ruta', required=True, dest='output_path')
options.add_argument('file', metavar='archivo')
data = dict(salida=1)
self.ns = dict(output=2)
exec(codigo, self.ns)
self.ns['output']
self.ns.update(output=3)
data.update(salida=4)
getattr(modulo, 'output')
patch('modulo.output')
"""
        self.assertEqual(apply_edits(source, lexical_edits('python', source, names)), expected)

    def test_bash_translates_embedded_python_and_shell(self):
        source = b"""salida=1
python3 - "$salida" <<'PY'
salida = 2
PY
cat > f <<'EOF'
#!/bin/sh
echo "$salida"
EOF
cat <<'EOF'
uso: salida
EOF
python3 -c 'salida = 3'
trap 'echo "$salida"' 0
"""
        expected = source.replace(b'salida', b'output').replace(b'uso: output', b'uso: salida')
        self.assertEqual(apply_edits(source, lexical_edits('bash', source, {'salida': 'output', 'salida_x': 'output_x'})), expected)


if __name__ == '__main__':
    unittest.main()
