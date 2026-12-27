import argparse
import csv
import keyword
import re
from collections import defaultdict
from pathlib import Path


DIRECTORY = Path(__file__).resolve().parent
GLOSSARY = DIRECTORY / 'glosario.csv'
FIELDS = ('español', 'inglés', 'tipo')
RUST_KEYWORDS = set('''
    Self abstract as async await become box break const continue crate do dyn else enum
    extern false final fn for gen if impl in let loop macro match mod move mut override
    priv pub ref return safe self static struct super trait true try type typeof union
    unsafe unsized use virtual where while yield
'''.split())
RESERVED = RUST_KEYWORDS | set(keyword.kwlist)
NAME = re.compile(r'[^\W\d]\w*\Z')
CRATE_NAME = re.compile(r'[^\W\d][\w-]*\Z')
PATH_NAME = re.compile(r'[\w.-]+\Z')
CATEGORIES = {'identifier', 'directory', 'crate', 'file'}


def read_glossary(path=GLOSSARY):
    entries = {}
    with path.open(encoding='utf-8', newline='') as source:
        reader = csv.DictReader(source)
        if tuple(reader.fieldnames or ()) != FIELDS:
            raise ValueError(f'{path}: expected columns {FIELDS}')
        for row in reader:
            original, translated, category = (row[field] for field in FIELDS)
            if not original or not translated or category not in CATEGORIES:
                raise ValueError(f'{path}:{reader.line_num}: incomplete glossary row')
            key = original, category
            if key in entries:
                raise ValueError(f'{path}:{reader.line_num}: repeated entry {key}')
            entries[key] = translated
    return entries


def problems(entries):
    translations = defaultdict(set)
    sources = defaultdict(set)
    for (original, category), translated in entries.items():
        translations[original].add(translated)
        sources[translated].add(original)
        if original == translated:
            continue
        pattern = {'identifier': NAME, 'crate': CRATE_NAME}.get(category, PATH_NAME)
        if not translated.isascii() or not pattern.fullmatch(translated):
            yield f'invalid {category}: {original} → {translated}'
        if category in {'identifier', 'crate'} and translated in RESERVED:
            yield f'reserved word: {original} → {translated}'
        if translated in {'.', '..'}:
            yield f'invalid path: {original} → {translated}'
    for original, targets in sorted(translations.items()):
        if len(targets) > 1:
            yield f'inconsistent translation: {original} → {", ".join(sorted(targets))}'
    for translated, originals in sorted(sources.items()):
        if len(originals) > 1:
            yield f'collision: {", ".join(sorted(originals))} → {translated}'


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument('--glossary', default=GLOSSARY, type=Path)
    cli.add_argument('--revision')
    options = cli.parse_args()
    entries = read_glossary(options.glossary)
    errors = list(problems(entries))
    if options.revision:
        # The parsers are only needed to read the sources.
        from inventory import gather

        expected = set(gather(options.revision))
        errors.extend(f'missing: {key}' for key in sorted(expected - entries.keys()))
        errors.extend(f'unexpected: {key}' for key in sorted(entries.keys() - expected))
    if errors:
        cli.exit(1, '\n'.join(errors) + '\n')
    print(f'{len(entries)} validated glossary entries')


if __name__ == '__main__':
    main()
