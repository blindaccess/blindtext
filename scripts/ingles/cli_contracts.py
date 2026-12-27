import csv
import re
from pathlib import Path

from inventory import parser, walk


CONTRACTS = Path(__file__).with_name('cli-contracts.csv')
CLI_SOURCES = (
    Path('crates/startup_layer/src/orden.rs'),
    Path('crates/startup_layer/src/orden/diagnostico.rs'),
    Path('crates/startup_layer/src/config/argumentos.rs'),
    Path('crates/startup_layer/src/screen_reader/configuracion.rs'),
)
ATTRIBUTE_KINDS = {b'command': 'subcommand', b'value': 'enum-value'}
DERIVE_ATTRIBUTES = {b'Subcommand': b'command', b'ValueEnum': b'value'}
CLI_NAME = re.compile(r'[a-z][a-z0-9-]*')


def read_cli_contracts(path=CONTRACTS):
    names = {}
    targets = set()
    with path.open(encoding='utf-8', newline='') as rows:
        for row in csv.DictReader(rows):
            kind, original, english = row['kind'], row['original'], row['english']
            if kind not in {'subcommand', 'option', 'enum-value'}:
                raise ValueError(f'Unknown CLI contract type: {kind}')
            if not CLI_NAME.fullmatch(original) or not CLI_NAME.fullmatch(english):
                raise ValueError(f'Invalid CLI name: {row}')
            if (kind, original) in names or (kind, english) in targets:
                raise ValueError(f'Duplicate CLI name: {row}')
            names[kind, original] = english
            targets.add((kind, english))
    return names


def attributes(node):
    sibling = node.prev_named_sibling
    while sibling is not None and sibling.type in {'attribute_item', 'line_comment', 'block_comment'}:
        if sibling.type == 'attribute_item':
            attribute = sibling.named_children[0]
            tokens = attribute.child_by_field_name('arguments')
            yield attribute.named_children[0].text, tokens
        sibling = sibling.prev_named_sibling


def existing_attribute(node, name):
    return next((tokens for kind, tokens in attributes(node) if kind == name), None)


def token_option(tokens, key):
    for index, node in enumerate(tokens.children[:-1]):
        if node.type != 'identifier' or node.text != key:
            continue
        if tokens.children[index + 1].type == '=':
            value = tokens.children[index + 2]
            if value.type != 'string_literal':
                raise ValueError(f'{key.decode()} must have a literal CLI name')
            return node.start_byte, value.end_byte, value.text[1:-1].decode()
        return node.start_byte, node.end_byte, None
    return None


def option_span(node, names):
    arguments = existing_attribute(node, b'arg')
    if arguments is None or (option := token_option(arguments, b'long')) is None:
        return
    start, end, explicit = option
    default = node.child_by_field_name('name').text.decode().replace('_', '-')
    original = explicit or default
    target = names.get(('option', original))
    if target is not None:
        yield start, end, f'long = "{target}", alias = "{original}"'


def kebab_case(name):
    first = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1-\2', name)
    return re.sub(r'([a-z0-9])([A-Z])', r'\1-\2', first).replace('_', '-').lower()


def variant_spans(enum, names):
    derive = existing_attribute(enum, b'derive')
    if derive is None:
        return
    kinds = [DERIVE_ATTRIBUTES.get(child.text) for child in derive.named_children]
    attribute = next((kind for kind in kinds if kind is not None), None)
    if attribute is None:
        return
    for variant in enum.child_by_field_name('body').named_children:
        if variant.type != 'enum_variant':
            continue
        default = kebab_case(variant.child_by_field_name('name').text.decode())
        arguments = existing_attribute(variant, attribute)
        existing = token_option(arguments, b'name') if arguments is not None else None
        original = existing[2] if existing is not None else default
        target = names.get((ATTRIBUTE_KINDS[attribute], original))
        if target is None:
            continue
        assignment = f'name = "{target}", alias = "{original}"'
        if existing is not None:
            yield existing[0], existing[1], assignment
        elif arguments is not None:
            position = arguments.start_byte + 1
            yield position, position, assignment + ', '
        else:
            yield variant.start_byte, variant.start_byte, f'#[{attribute.decode()}({assignment})]\n    '


def cli_spans(source, names):
    root = parser('rust').parse(source).root_node
    for node in walk(root):
        if node.type == 'field_declaration':
            yield from option_span(node, names)
        elif node.type == 'enum_item':
            yield from variant_spans(node, names)
