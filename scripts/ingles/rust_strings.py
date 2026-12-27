import re

from inventory import parser, walk


FORMAT_INPUT = {
    'assert': 1, 'assert_eq': 2, 'assert_ne': 2,
    'bail': 0, 'debug_assert': 1, 'debug_assert_eq': 2, 'debug_assert_ne': 2,
    'ensure': 1, 'error': 0, 'eprint': 0, 'eprintln': 0,
    'format': 0, 'format_args': 0, 'panic': 0, 'print': 0, 'println': 0,
    'prop_assert': 1, 'prop_assert_eq': 2, 'prop_assert_ne': 2,
    'todo': 0, 'unimplemented': 0, 'unreachable': 0, 'write': 1, 'writeln': 1,
}
STRING_TYPES = {'string_literal', 'raw_string_literal'}
FORMAT_FIELD = re.compile(rb'\{\{|\}\}|\{([^{}]*)\}')
CAPTURE = re.compile(rb'^([A-Za-z_]\w*)|([A-Za-z_]\w*)\$')
SERDE_PATH = re.compile(
    rb'\b(?:default|deserialize_with|serialize_with|skip_serializing_if|with)\s*=\s*"'
    rb'((?:::)?[A-Za-z_]\w*(?:::[A-Za-z_]\w*)*)"'
)
PATH_IDENTIFIER = re.compile(rb'[A-Za-z_]\w*')


def macro_argument(token_tree, index):
    arguments = [[]]
    for child in token_tree.children[1:-1]:
        if child.type == ',':
            arguments.append([])
        elif child.type not in {'line_comment', 'block_comment'}:
            arguments[-1].append(child)
    if index < len(arguments) and len(arguments[index]) == 1:
        candidate = arguments[index][0]
        if candidate.type in STRING_TYPES:
            return candidate
    return None


def format_strings(source):
    for node in walk(parser('rust').parse(source).root_node):
        if node.type != 'token_tree':
            continue
        index = format_position(node)
        if index is not None:
            candidate = macro_argument(node, index)
            if candidate is not None:
                yield candidate


def format_position(tokens):
    parent = tokens.parent
    if parent.type == 'macro_invocation':
        name = parent.child_by_field_name('macro').text.decode().rsplit('::', 1)[-1]
        return FORMAT_INPUT.get(name)
    if parent.type == 'attribute' and parent.named_children[0].text == b'error':
        return FORMAT_INPUT['error']
    if parent.type == 'token_tree':
        bang = tokens.prev_sibling
        if bang is not None and bang.type == '!' and (name := bang.prev_sibling) is not None:
            return FORMAT_INPUT.get(name.text.decode())
    return None


def capture_spans(source):
    for node in format_strings(source):
        for field in FORMAT_FIELD.finditer(node.text):
            contents = field.group(1)
            if contents is None:
                continue
            for capture in CAPTURE.finditer(contents):
                group = capture.lastindex
                start = node.start_byte + field.start(1) + capture.start(group)
                end = start + len(capture[group])
                yield start, end, capture[group].decode()


def serde_path_spans(source):
    for node in walk(parser('rust').parse(source).root_node):
        if node.type != 'attribute' or node.named_children[0].text != b'serde':
            continue
        arguments = node.child_by_field_name('arguments')
        if arguments is None:
            continue
        for reference in SERDE_PATH.finditer(arguments.text):
            for identifier in PATH_IDENTIFIER.finditer(reference[1]):
                start = arguments.start_byte + reference.start(1) + identifier.start()
                yield start, start + len(identifier[0]), identifier[0].decode()
