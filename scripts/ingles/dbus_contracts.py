import csv
import re
from pathlib import Path

from inventory import parser, walk


CONTRACTS = Path(__file__).with_name('dbus-contracts.csv')
DBUS_NAME = rb'(?<![\w.])org\.blindtext(?:\.[A-Za-z_][A-Za-z_0-9]*)+(?![\w.])'
DBUS_PATH = rb'(?<![\w/])/org/blindtext(?:/[A-Za-z_0-9]+)*(?![\w/])'
CONTRACT_NAME = re.compile(DBUS_NAME)
CONTRACT_PATH = re.compile(DBUS_PATH)
CONTRACT = re.compile(DBUS_NAME + b'|' + DBUS_PATH)
KEYBOARD_MEMBER = {b'Estado': 'State', b'Preparar': 'Prepare', b'Salir': 'Exit'}
KEYBOARD_ARGUMENT = {b'activa': 'active', b'texto': 'spoken_text'}
KEYBOARD_XML = re.compile(rb'<(method|arg) name="([A-Za-z_]+)"')
KEYBOARD_PROBES = {'sonda-gtk-teclado.py', 'sonda-dobletoque-kwin.py', 'sonda-entrega-teclado.py'}
PATTERNS = {'dbus-name': CONTRACT_NAME, 'dbus-path': CONTRACT_PATH}


def read_dbus_contracts(path=CONTRACTS):
    contracts = {}
    destinations = set()
    with path.open(encoding='utf-8', newline='') as source:
        for row in csv.DictReader(source):
            original = row['original'].encode('ascii')
            english = row['english'].encode('ascii')
            pattern = PATTERNS[row['kind']]
            if not pattern.fullmatch(original) or not pattern.fullmatch(english):
                raise ValueError(f'Invalid D-Bus name or path: {row}')
            if original in contracts or english in destinations:
                raise ValueError(f'Duplicate D-Bus name or path: {row}')
            contracts[original] = english
            destinations.add(english)
    if any(target in contracts and target != original for original, target in contracts.items()):
        raise ValueError('D-Bus destinations cannot also be different original names')
    return contracts


def literal_segments(language, source):
    if language == 'xml':
        yield 0, source
        return
    for node in walk(parser(language).parse(source).root_node):
        if node.type == 'string_content':
            yield node.start_byte, node.text


def dbus_spans(language, source, contracts):
    if not any(prefix in source for prefix in (b'org.blindtext', b'/org/blindtext')):
        return
    for offset, content in literal_segments(language, source):
        for match in CONTRACT.finditer(content):
            name = match[0]
            target = contracts.get(name)
            if target is not None and target != name:
                yield offset + match.start(), offset + match.end(), target.decode('ascii')


def keyboard_member_spans(source, path):
    if path.name not in KEYBOARD_PROBES:
        return
    tree = parser('python').parse(source).root_node
    for node in walk(tree):
        if node.type != 'string_content':
            continue
        content = node.text
        if b'<interface name="org.blindtext.' in content:
            for match in KEYBOARD_XML.finditer(content):
                names = KEYBOARD_MEMBER if match[1] == b'method' else KEYBOARD_ARGUMENT
                target = names.get(match[2])
                if target is not None:
                    yield node.start_byte + match.start(2), node.start_byte + match.end(2), target
        elif content in KEYBOARD_MEMBER and is_keyboard_method(node):
            yield node.start_byte, node.end_byte, KEYBOARD_MEMBER[content]


def is_keyboard_method(node):
    literal = node.parent
    context = literal.parent
    if context.type == 'comparison_operator':
        return context.named_children[0].text == b'metodo'
    if context.type != 'argument_list' or literal != context.named_children[0]:
        return False
    call = context.parent.child_by_field_name('function')
    return call is not None and call.text == b'rpc_gtk'
