import argparse
import re
import subprocess
from collections import Counter
from dataclasses import dataclass
from errno import EEXIST, ENOENT, ENOTEMPTY
from pathlib import Path

from cli_contracts import CLI_SOURCES, cli_spans, read_cli_contracts
from dbus_contracts import dbus_spans, keyboard_member_spans, read_dbus_contracts
from glossary import GLOSSARY, problems, read_glossary
from inventory import LANGUAGES, git, identifier_spans, parser, tracked_files, tracked_sources, walk
from paths import (
    cargo_target_names,
    generated_manifest_spans,
    internal_path_references,
    internal_reference_spans,
    move_with_parent,
    path_map,
    path_spans,
)
from rust_strings import capture_spans, serde_path_spans
from script_sources import (
    comment_edits,
    embedded_edits,
    protected_python_names,
    python_reference_edits,
    script_functions,
)


@dataclass(frozen=True)
class Change:
    source: Path
    destination: Path
    contents: bytes | None


def test_definitions(source):
    for node in walk(parser('rust').parse(source).root_node):
        if node.type != 'function_item':
            continue
        previous = node.prev_named_sibling
        while previous is not None and previous.type in {'attribute_item', 'line_comment', 'block_comment'}:
            attribute = next(iter(previous.named_children), None)
            if attribute is not None and attribute.text == b'test':
                yield node.child_by_field_name('name').text.decode()
                break
            previous = previous.prev_named_sibling


def isolated_test_names(sources, names):
    identifiers = Counter()
    definitions = Counter()
    other_sources = []
    for path in sources:
        if path.suffix == '.rs':
            source = Path(path).read_bytes()
            identifiers.update(name for _, _, name in identifier_spans('rust', source))
            definitions.update(test_definitions(source))
        elif path.suffix in {'.py', '.sh', '.toml'}:
            other_sources.append(Path(path).read_bytes())
    isolated = {name for name in names if definitions[name] and definitions[name] == identifiers[name]}
    for source in other_sources:
        isolated.difference_update(match.decode() for match in re.findall(rb'[A-Za-z_]\w*', source))
    return {name: names[name] for name in isolated}


def original_names(entries, categories):
    return {original: target for (original, category), target in entries.items()
            if original != target and category in categories}


def translations(entries, stage, selected):
    names = original_names(entries, {'identifier'})
    paths = original_names(entries, {'crate', 'directory', 'file'})
    if stage == 'paths':
        names = {name: target for name, target in names.items() if name in paths}
    else:
        names = {name: target for name, target in names.items() if name not in paths}
    if selected is not None:
        unknown = selected - names.keys()
        if unknown:
            raise ValueError('No translation in this stage: ' + ', '.join(sorted(unknown)))
        names = {name: names[name] for name in selected}
    return names


def apply_edits(source, edits):
    chunks = []
    cursor = 0
    for start, end, target in sorted(set(edits)):
        if start < cursor:
            raise ValueError('Overlapping edits at byte ' + str(start))
        chunks.extend((source[cursor:start], target.encode('ascii')))
        cursor = end
    return b''.join([*chunks, source[cursor:]])


def syntax_errors(language, source):
    return sum(node.is_error or node.is_missing for node in walk(parser(language).parse(source).root_node))


def lexical_edits(language, source, names):
    protected = protected_python_names(source) if language == 'python' else set()
    for start, end, name in identifier_spans(language, source):
        if name in names and start not in protected:
            yield start, end, names[name]
    if language in {'python', 'bash'}:
        yield from comment_edits(language, source, names)
    if language == 'python':
        yield from python_reference_edits(source, names, script_functions())
    if language == 'bash':
        yield from embedded_edits(source, names, script_functions())
    if language == 'rust':
        for references in (capture_spans, serde_path_spans):
            for start, end, name in references(source):
                if name in names:
                    yield start, end, names[name]


def rewrite(path, language, names, paths, crate_names, target_names):
    if language is None:
        source = Path(path).read_bytes() if path.suffix == '.json' and paths else b''
        edits = list(generated_manifest_spans(path, source, paths))
        return apply_edits(source, edits) if edits else None
    source = Path(path).read_bytes()
    edits = list(lexical_edits(language, source, names))
    if paths:
        edits.extend(path_spans(language, path, source, paths, crate_names, target_names))
    if not edits:
        return None
    result = apply_edits(source, edits)
    if syntax_errors(language, result) > syntax_errors(language, source):
        raise ValueError(f'{path}: translations introduced a syntax error')
    return result


def checked_path(path):
    if any(candidate.is_symlink() for candidate in (path, *path.parents)):
        raise ValueError(f'{path}: symbolic links are outside the migration')
    return path


def plan(entries, stage, selected, rust_paths=False, restricted_names=None, under=None):
    sources = sorted(tracked_sources())
    if stage == 'paths' and selected is not None:
        path_names = original_names(entries, {'crate', 'directory', 'file'})
        unknown = selected - path_names.keys()
        if unknown:
            raise ValueError('No path translation: ' + ', '.join(sorted(unknown)))
        entries = {key: value for key, value in entries.items() if key[0] in selected}
        selected = None
    names = translations(entries, stage, selected)
    if stage == 'rust-tests':
        names = isolated_test_names(sources, names)
    path_sources = [path for path in sources if path.suffix == '.rs'] if rust_paths else sources
    paths = path_map(path_sources, entries) if stage == 'paths' else {}
    if under is not None:
        paths = {source: destination for source, destination in paths.items() if source.parts[:1] == (under,)}
    if paths:
        sources = sorted(tracked_files())
        move_with_parent(paths, sources)
    crate_names = original_names(entries, {'crate'}) if paths else {}
    target_names = cargo_target_names(paths)
    internal_references = internal_path_references(names) if stage == 'paths' else {}
    changes = []
    restrictions = restricted_names or {}
    destinations = set()
    for path in sources:
        source = checked_path(Path(path))
        destination = checked_path(Path(paths.get(path, path)))
        folded = str(destination).casefold()
        if folded in destinations:
            raise ValueError(f'{destination}: duplicate destination path')
        destinations.add(folded)
        if destination != source and destination.exists():
            raise ValueError(f'{destination}: destination already exists')
        language = LANGUAGES.get(path.suffix)
        if stage == 'rust-tests' and language != 'rust':
            continue
        if stage == 'rust' and language not in {'rust', 'c'}:
            continue
        if stage == 'scripts' and language in {'rust', 'c', 'toml'}:
            continue
        lexical_names = {} if rust_paths and language != 'rust' else names
        if restrictions:
            lexical_names = {name: target for name, target in lexical_names.items()
                             if name not in restrictions or path in restrictions[name]}
        contents = rewrite(path, language, lexical_names, paths, crate_names, target_names)
        if path in internal_references:
            original = contents if contents is not None else source.read_bytes()
            edits = list(internal_reference_spans(path, original, internal_references[path]))
            if edits:
                contents = apply_edits(original, edits)
        if contents is not None or destination != source:
            changes.append(Change(source, destination, contents))
    return changes


def plan_dbus():
    contracts = read_dbus_contracts()
    changes = []
    for name in tracked_sources():
        language = LANGUAGES.get(name.suffix, name.suffix.removeprefix('.'))
        if language not in {'rust', 'python', 'xml'}:
            continue
        path = checked_path(Path(name))
        source = path.read_bytes()
        edits = list(dbus_spans(language, source, contracts))
        if language == 'python':
            edits.extend(keyboard_member_spans(source, path))
        if edits:
            changes.append(Change(path, path, apply_edits(source, edits)))
    return changes


def plan_cli():
    names = read_cli_contracts()
    changes = []
    for name in CLI_SOURCES:
        path = checked_path(name)
        source = path.read_bytes()
        edits = list(cli_spans(source, names))
        if edits:
            changes.append(Change(path, path, apply_edits(source, edits)))
    return changes


def apply(changes):
    source_directories = set()
    for change in changes:
        if change.source != change.destination:
            change.destination.parent.mkdir(parents=True, exist_ok=True)
            subprocess.run(['git', 'mv', '--', str(change.source), str(change.destination)], check=True)
            source_directories.update(parent for parent in change.source.parents if parent != Path('.'))
        if change.contents is not None:
            change.destination.write_bytes(change.contents)
    for directory in sorted(source_directories, key=lambda item: (-len(item.parts), item)):
        try:
            directory.rmdir()
        except OSError as error:
            if error.errno not in {EEXIST, ENOENT, ENOTEMPTY}:
                raise


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument('stage', choices=('rust-tests', 'rust', 'scripts', 'paths', 'dbus', 'cli'))
    cli.add_argument('--glossary', default=GLOSSARY, type=Path)
    cli.add_argument('--only', type=Path)
    cli.add_argument('--apply', action='store_true')
    cli.add_argument('--rust-paths', action='store_true')
    cli.add_argument('--under', help='move only files below this top-level directory')
    cli.add_argument('--restrict', action='append', nargs=2, default=[],
                     metavar=('IDENTIFIER', 'FILE'))
    options = cli.parse_args()
    if (options.rust_paths or options.restrict or options.under) and options.stage != 'paths':
        cli.error('--rust-paths, --restrict and --under require the paths stage')
    restrictions = {}
    for name, filename in options.restrict:
        restrictions.setdefault(name, set()).add(Path(filename))
    if Path.cwd().resolve() != Path(__file__).resolve().parents[2] or git('rev-parse', '--show-prefix').strip():
        cli.error('run from the root of the worktree')
    if options.apply and git('status', '--porcelain', '-z', '--', '.', ':(exclude)docs/**'):
        cli.error('commit or set aside existing changes before applying a migration stage')
    selected = set(options.only.read_text(encoding='utf-8').split()) if options.only else None
    entries = read_glossary(options.glossary)
    errors = list(problems(entries))
    if errors:
        cli.exit(1, '\n'.join(errors) + '\n')
    contract_stages = {'dbus': plan_dbus, 'cli': plan_cli}
    contract = contract_stages.get(options.stage)
    if contract is not None and selected is not None:
        cli.error('apply external contract names together')
    changes = contract() if contract is not None else plan(
        entries, options.stage, selected, rust_paths=options.rust_paths, restricted_names=restrictions,
        under=options.under,
    )
    if options.apply:
        apply(changes)
    for change in changes:
        if change.source == change.destination:
            print(change.source)
        else:
            print(f'{change.source} → {change.destination}')
    print(f'{len(changes)} files')


if __name__ == '__main__':
    main()
