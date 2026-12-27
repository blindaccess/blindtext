import posixpath
import re
from functools import cache
from pathlib import PurePosixPath

from cli_contracts import CLI_SOURCES, read_cli_contracts
from inventory import parser, path_entries, walk


PATH_TOKEN = re.compile(rb'(?<![\w./-])(?:\.\.?/)*[\w.-]+(?:/[\w.-]+)*(?![\w./-])')
PATH_NODES = {
    'rust': {'string_content'},
    'python': {'string_content'},
    'bash': {'word', 'string_content', 'raw_string'},
    'c': {'string_content'},
    'toml': {'string'},
}
SHELL_OUTPUT = {'echo', 'printf', 'salida_aviso', 'salida_error'}
CARGO_TARGET_DIRECTORIES = {
    b'bench': 'benches',
    b'bin': 'src/bin',
    b'example': 'examples',
    b'test': 'tests',
}


CARGO_PACKAGE_OPTIONS = {b'-p', b'--package', b'--exclude'}
CARGO_SHELL_WRAPPERS = {b'command', b'env', b'flock', b'ionice', b'nice', b'timeout', b'paso'}


INTERNAL_PATH_REFERENCES = {
    'medicion': {
        'Cargo.toml': ('[profile.{name}]',),
        'scripts/verificar.sh': ('--profile {name} ', '/{name}/examples/'),
    },
    'ruta': {
        'scripts/estandar_global/comun.py': ("{'{name}': ruta,",),
        'scripts/estandar_global/pruebas.py': ("('{name}', 'codigo',",),
    },
}


def internal_path_references(names):
    references = {}
    for name, files in INTERNAL_PATH_REFERENCES.items():
        if name not in names:
            continue
        for path, patterns in files.items():
            references[PurePosixPath(path)] = [
                (pattern.replace('{name}', name).encode(),
                 pattern.replace('{name}', names[name]))
                for pattern in patterns
            ]
    return references


def internal_reference_spans(path, source, references):
    for original, translated in references:
        start = source.find(original)
        if start < 0 and translated.encode() in source:
            continue
        if start < 0 or source.find(original, start + len(original)) >= 0:
            raise ValueError(f'{path}: expected one reference to {original.decode()}')
        yield start, start + len(original), translated


def cargo_target_names(paths):
    names = {}
    for source, destination in paths.items():
        if len(source.parts) < 4 or source.parts[0] != 'crates' or source.suffix != '.rs':
            continue
        relative = PurePosixPath(*source.parts[2:])
        for kind, directory in CARGO_TARGET_DIRECTORIES.items():
            base = PurePosixPath(directory)
            if relative.parent == base:
                names.setdefault(b'--' + kind, {})[source.stem] = destination.stem
            elif relative.parent.parent == base and relative.name == 'main.rs':
                names.setdefault(b'--' + kind, {})[source.parent.name] = destination.parent.name
    return names


def cargo_argument_spans(arguments, options):
    pending = None
    for argument in arguments:
        value = argument.text.strip(b'"\'')
        if value == b'--':
            break
        flag, separator, attached = value.partition(b'=')
        if flag in options:
            pending = options[flag]
            if not separator:
                continue
            value = attached
        if pending is not None:
            target = pending.get(value.decode())
            if target is not None and target.encode('ascii') != value:
                start = argument.start_byte + argument.text.index(value, len(flag) if separator else 0)
                yield start, start + len(value), target
        pending = None


def cargo_command_spans(language, tree, crate_names, target_names):
    options = {flag: crate_names for flag in CARGO_PACKAGE_OPTIONS}
    options.update(target_names)
    for node in walk(tree):
        if language == 'bash' and node.type == 'command':
            command = node.child_by_field_name('name')
            if command is None or command.text not in {b'cargo', *CARGO_SHELL_WRAPPERS}:
                continue
            arguments = [command, *node.children_by_field_name('argument')]
        elif language == 'python' and node.type in {'list', 'tuple'}:
            arguments = node.named_children
            if not arguments or arguments[0].text.strip(b'"\'') != b'cargo':
                continue
        else:
            continue
        for index, argument in enumerate(arguments):
            if argument.text.strip(b'"\'') == b'cargo':
                yield from cargo_argument_spans(arguments[index + 1:], options)
                break


def translated_path(path, glossary):
    entries = tuple(path_entries(path))
    translated = [glossary.get(entry, entry[0]) for entry in entries]
    translated[-1] += path.suffix
    return PurePosixPath(*translated)


def path_map(sources, glossary):
    result = {}
    for path in sources:
        translated = translated_path(path, glossary)
        for parent, new_parent in zip(reversed(path.parents), reversed(translated.parents), strict=True):
            result[parent] = new_parent
        result[path] = translated
    return result


def move_with_parent(paths, files):
    for path in files:
        if path not in paths:
            parent = next((item for item in path.parents if item in paths), PurePosixPath('.'))
            paths[path] = paths.get(parent, parent) / path.relative_to(parent)


def is_shell_output(node):
    current = node.parent
    while current is not None:
        if current.type == 'command':
            name = current.child_by_field_name('name')
            return name is not None and name.text.decode() in SHELL_OUTPUT
        current = current.parent
    return False


def path_replacement(token, path, paths):
    if token.startswith('docs/') or '/docs/' in token:
        return token
    direct = PurePosixPath(token)
    if '/' in token and direct in paths:
        return str(paths[direct])
    relative = PurePosixPath(posixpath.normpath(str(path.parent / direct)))
    target = paths.get(relative)
    if target is None or relative == target:
        return token
    result = posixpath.relpath(target, paths[path].parent)
    if token.startswith('./') and not result.startswith('.'):
        return './' + result
    return result


def generated_manifest_spans(path, source, paths):
    if path.as_posix() != 'recursos/unicode/procedencia-emojis.json':
        return
    for match in re.finditer(rb'"(crates/[\w./-]+\.rs)"', source):
        original = match[1].decode()
        translated = path_replacement(original, path, paths)
        if translated != original:
            yield match.start(1), match.end(1), translated


def renamed_cargo_targets(manifest, tree, paths):
    for table in tree.named_children:
        if table.type != 'table_array_element':
            continue
        directory = CARGO_TARGET_DIRECTORIES.get(table.named_children[0].text)
        if directory is None:
            continue
        fields = {
            pair.named_children[0].text: pair.named_children[1]
            for pair in table.named_children[1:] if pair.type == 'pair'
        }
        if b'path' in fields or b'name' not in fields:
            continue
        value = fields[b'name']
        original = value.text.strip(b'"\'').decode()
        base = manifest.parent / directory / original
        direct = base.parent / (base.name + '.rs')
        nested = base / 'main.rs'
        if direct in paths:
            target = paths[direct].stem
        elif nested in paths:
            target = paths[nested].parent.name
        else:
            continue
        if original != target:
            yield value.start_byte + 1, value.end_byte - 1, target


def function_is(node, name):
    while node is not None:
        if node.type == 'function_item':
            return node.child_by_field_name('name').text == name
        node = node.parent
    return False


def inside_tests(node):
    while node is not None:
        if node.type == 'mod_item':
            return node.child_by_field_name('name').text in {b'pruebas', b'tests', b'test_suite'}
        node = node.parent
    return False


def architecture_crate_spans(node, crate_names, test_file):
    if function_is(node, b'nombre'):
        return
    if node.text.decode() in crate_names:
        yield node.start_byte, node.end_byte, crate_names[node.text.decode()]
        return
    if not test_file and not inside_tests(node):
        return
    for word in re.finditer(rb'\b[A-Za-z_]\w*\b', node.text):
        preceding = node.text[:word.start()]
        if re.search(rb'\b(?:capa|solo) (?:\\\s+)?$', preceding):
            continue
        if b', salvo ' in preceding or node.text[word.end():].endswith(b' su capa antes de usarlo'):
            continue
        original = word[0].decode()
        if original in crate_names:
            yield node.start_byte + word.start(), node.start_byte + word.end(), crate_names[original]


@cache
def cli_words():
    names = read_cli_contracts()
    return {original for _, original in names} | set(names.values())


def path_spans(language, path, source, paths, crate_names, target_names=None):
    if language not in PATH_NODES:
        return
    tree = parser(language).parse(source).root_node
    if path.name == 'Cargo.toml':
        yield from renamed_cargo_targets(path, tree, paths)
    command_edits = []
    if language in {'bash', 'python'}:
        if target_names is None:
            target_names = cargo_target_names(paths)
        command_edits = list(cargo_command_spans(language, tree, crate_names, target_names))
        yield from command_edits
    for node in walk(tree):
        if node.type not in PATH_NODES[language]:
            continue
        if language == 'bash' and is_shell_output(node):
            continue
        if language == 'rust' and path.parts[:3] == ('crates', 'generador_interfaces', 'src'):
            crate_import = re.match(rb'\s*use (\w+)::', node.text)
            if crate_import is not None and (crate := crate_import[1].decode()) in crate_names:
                yield (node.start_byte + crate_import.start(1),
                       node.start_byte + crate_import.end(1), crate_names[crate])
                continue
        if language == 'rust' and path.parts[:2] == ('crates', 'pruebas_arquitectura'):
            edits = list(architecture_crate_spans(node, crate_names, path.parts[2] == 'tests'))
            if edits:
                yield from edits
                continue
        value = node.text.strip(b'\"\'')
        match = PATH_TOKEN.fullmatch(value.lstrip(b'/'))
        if match is None:
            continue
        original = match[0].decode()
        # CLI alternatives can share a name with a source directory.
        if language == 'rust' and path in CLI_SOURCES and original in cli_words():
            continue
        translated = path_replacement(original, path, paths)
        if translated == original and path.name in {'Cargo.toml', 'Cargo.lock', 'deny.toml'}:
            translated = crate_names.get(original, original)
        if translated != original:
            start = node.start_byte + node.text.index(match[0])
            end = start + len(match[0])
            if not any(left < end and start < right for left, right, _ in command_edits):
                yield start, end, translated
