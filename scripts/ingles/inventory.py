import argparse
import csv
import re
import subprocess
from collections import Counter, defaultdict
from functools import cache
from importlib import import_module
from pathlib import Path, PurePosixPath

from tree_sitter import Language, Parser

from glossary import NAME

LANGUAGES = {
    '.rs': 'rust',
    '.py': 'python',
    '.sh': 'bash',
    '.c': 'c',
    '.toml': 'toml',
    '.lock': 'toml',
}
IDENTIFIERS = {
    'rust': {'identifier', 'type_identifier', 'field_identifier', 'shorthand_field_identifier', 'metavariable'},
    'python': {'identifier'},
    'bash': {'variable_name'},
    'c': {'identifier', 'type_identifier', 'field_identifier', 'statement_identifier'},
    'toml': {'bare_key'},
}
CODE_PATHS = {'crates', 'scripts', 'interfaces', 'datos', 'recursos', '.cargo'}
CODE_ASSETS = {'.service', '.rules', '.xkb', '.xml', '.json'}
COMPONENT = re.compile(
    r'[A-Z\d]+(?=[A-Z][a-z]|[_\-.]|$)|[A-Z]?[a-zÀ-ÿ]+|\d+|[^_\-.]+'
)


def git(*arguments):
    return subprocess.check_output(['git', *arguments])


def tracked_files(revision=None):
    output = git('ls-files', '-z') if revision is None else git(
        'ls-tree', '-r', '--name-only', '-z', revision
    )
    for name in output.decode().split('\0'):
        if name:
            path = PurePosixPath(name)
            if path.parts[0] != 'docs' and path.parts[:2] not in {('scripts', 'ingles'), ('scripts', 'estandar_global')}:
                yield path


def tracked_sources(revision=None):
    for path in tracked_files(revision):
        if path.suffix in LANGUAGES or path.parts[0] in CODE_PATHS and path.suffix in CODE_ASSETS:
            yield path


@cache
def parser(language):
    grammar = import_module('tree_sitter_' + language)
    return Parser(Language(grammar.language()))


def walk(node):
    pending = [node]
    while pending:
        current = pending.pop()
        yield current
        pending.extend(reversed(current.named_children))


def bash_identifier(node):
    parent = node.parent
    if node.type == 'word' and parent is not None:
        if parent.type == 'command_name':
            return True
        if parent.type == 'function_definition':
            return parent.child_by_field_name('name') == node
        if parent.type == 'command':
            command = parent.child_by_field_name('name').text
            return command in {b'read', b'unset', b'getopts'} and not node.text.startswith(b'-')
    return False


def identifier_spans(language, source):
    tree = parser(language).parse(source)
    for node in walk(tree.root_node):
        if node.type not in IDENTIFIERS[language] and not (
            language == 'bash' and bash_identifier(node)
        ):
            continue
        start = node.start_byte
        token = node.text.decode()
        if language == 'rust':
            prefix = 2 if token.startswith('r#') else int(token.startswith('$'))
            start += prefix
            token = token[prefix:]
        if NAME.fullmatch(token):
            yield start, node.end_byte, token


def path_entries(path):
    for offset, part in enumerate(path.parts[:-1]):
        yield part, 'crate' if offset == 1 and path.parts[0] == 'crates' else 'directory'
    yield path.stem, 'file'


def gather(revision=None):
    entries = defaultdict(Counter)
    for path in tracked_sources(revision):
        for name, category in path_entries(path):
            entries[name, category][str(path)] += 1
        language = LANGUAGES.get(path.suffix)
        if language is None:
            continue
        source = Path(path).read_bytes() if revision is None else git('show', f'{revision}:{path}')
        for _, _, name in identifier_spans(language, source):
            entries[name, 'identifier'][str(path)] += 1
    return entries


def write_glossary(output, entries):
    writer = csv.writer(output, lineterminator='\n')
    writer.writerow(('español', 'inglés', 'tipo'))
    for name, category in sorted(entries, key=lambda entry: (entry[0].casefold(), *entry)):
        writer.writerow((name, '', category))


def write_components(output, entries):
    counts = Counter()
    examples = defaultdict(Counter)
    for (name, _), locations in entries.items():
        for component in {part.casefold() for part in COMPONENT.findall(name) if part.isalpha()}:
            counts[component] += 1
            examples[component][name] += locations.total()
    writer = csv.writer(output, delimiter='\t', lineterminator='\n')
    for component, count in sorted(counts.items(), key=lambda entry: (-entry[1], entry[0])):
        samples = ','.join(name for name, _ in examples[component].most_common(3))
        writer.writerow((component, count, samples))


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument('--revision')
    cli.add_argument('--glossary', type=Path, required=True)
    cli.add_argument('--components', type=Path)
    options = cli.parse_args()
    entries = gather(options.revision)
    with options.glossary.open('w', encoding='utf-8', newline='') as output:
        write_glossary(output, entries)
    if options.components:
        with options.components.open('w', encoding='utf-8', newline='') as output:
            write_components(output, entries)


if __name__ == '__main__':
    main()
