import re
from functools import cache
from pathlib import Path

from inventory import identifier_spans, parser, tracked_sources, walk


REFLECTION = {b'getattr', b'hasattr', b'setattr', b'delattr'}
PATCHERS = {b'patch', b'mock.patch', b'unittest.mock.patch'}
PATCH_OBJECTS = {b'patch.object', b'mock.patch.object', b'unittest.mock.patch.object'}
PYTHON_COMMANDS = {b'python', b'python3'}
COMMENT_NAME = re.compile(r'[^\W\d]\w*')


# Yields the language and byte range of Python or shell code embedded in a Bash source.
def embedded_regions(source):
    for node in walk(parser('bash').parse(source).root_node):
        if node.type == 'heredoc_redirect':
            region = heredoc_region(node)
            if region is not None:
                yield region
        elif node.type == 'command':
            region = inline_python(node) or trap_handler(node)
            if region is not None:
                yield region


# Finds the single-quoted handler of `trap '...' SIGNAL`.
def trap_handler(node):
    name = node.child_by_field_name('name')
    arguments = node.children_by_field_name('argument')
    if name is None or name.text != b'trap' or not arguments or arguments[0].type != 'raw_string':
        return None
    return 'bash', arguments[0].start_byte + 1, arguments[0].end_byte - 1


# Bash words passed as arguments that name a shell function, such as `trap limpiar 0`.
def shell_function_words(source, names, functions):
    for node in walk(parser('bash').parse(source).root_node):
        if node.type != 'word' or node.parent is None or node.parent.type not in {'command', 'array'}:
            continue
        if node.parent.type == 'command' and node.parent.child_by_field_name('name') == node:
            continue
        if node.text.decode() not in functions:
            continue
        name = node.text.decode()
        if name in names:
            yield node.start_byte, node.end_byte, names[name]


# Functions defined in the tracked shell scripts.
@cache
def shell_functions():
    functions = set()
    for path in tracked_sources():
        if path.suffix == '.sh':
            for node in walk(parser('bash').parse(Path(path).read_bytes()).root_node):
                if node.type == 'function_definition':
                    functions.add(node.child_by_field_name('name').text.decode())
    return frozenset(functions)


# Picks the language of a quoted heredoc body from its shebang, delimiter or command.
def heredoc_region(node):
    start = next((child for child in node.children if child.type == 'heredoc_start'), None)
    body = next((child for child in node.children if child.type == 'heredoc_body'), None)
    if start is None or body is None or not start.text[:1] in {b"'", b'"'}:
        return None
    delimiter = start.text.strip(b'\'"')
    first_line = body.text.split(b'\n', 1)[0]
    command = node.parent.child_by_field_name('body') if node.parent is not None else None
    name = command.child_by_field_name('name') if command is not None and command.type == 'command' else None
    if first_line.startswith(b'#!'):
        language = 'python' if b'python' in first_line else 'bash'
    elif delimiter.startswith(b'PY') or delimiter == b'GUARDIA' or name is not None and name.text in PYTHON_COMMANDS:
        language = 'python'
    else:
        return None
    return language, body.start_byte, body.end_byte


# Finds the single-quoted program of `python3 -c '...'`.
def inline_python(node):
    name = node.child_by_field_name('name')
    if name is None or name.text not in PYTHON_COMMANDS:
        return None
    arguments = node.children_by_field_name('argument')
    for flag, program in zip(arguments, arguments[1:]):
        if flag.text == b'-c' and program.type == 'raw_string':
            return 'python', program.start_byte + 1, program.end_byte - 1
    return None


# Translates identifiers inside the code embedded in a Bash source.
def embedded_edits(source, names, functions=frozenset()):
    yield from shell_function_words(source, names, shell_functions())
    for language, start, end in embedded_regions(source):
        code = source[start:end]
        yield from ((start + begin, start + finish, target)
                    for begin, finish, target in comment_edits(language, code, names))
        protected = protected_python_names(code) if language == 'python' else set()
        for begin, finish, name in identifier_spans(language, code):
            if name in names and begin not in protected:
                yield start + begin, start + finish, names[name]
        if language == 'python':
            for begin, finish, target in python_reference_edits(code, names, functions):
                yield start + begin, start + finish, target


# Byte offsets of keyword names that become dictionary keys through `dict(...)`, `.update(...)` or `**fields`.
def protected_python_names(source):
    tree = parser('python').parse(source)
    collectors = keyword_collectors(tree.root_node)
    spaces = namespaces(tree.root_node)
    protected = set()
    for node in walk(tree.root_node):
        if node.type != 'call':
            continue
        function = node.child_by_field_name('function')
        callee = function.text.rsplit(b'.', 1)[-1]
        if function.type == 'attribute' and callee == b'update':
            if function.child_by_field_name('object').text in spaces:
                continue
            collectors.setdefault(b'update', set())
        elif callee not in collectors or callee == b'dict' and namespace_assignment(node, spaces):
            continue
        arguments = node.child_by_field_name('arguments')
        if arguments.type != 'argument_list':
            continue
        for argument in arguments.named_children:
            name = argument.child_by_field_name('name') if argument.type == 'keyword_argument' else None
            if name is not None and name.text not in collectors[callee]:
                protected.add(name.start_byte)
    return protected


# Functions that gather extra keyword arguments, with their named parameters.
def keyword_collectors(root):
    collectors = {b'dict': set()}
    for node in walk(root):
        if node.type != 'function_definition':
            continue
        parameters = node.child_by_field_name('parameters').named_children
        if any(parameter.type == 'dictionary_splat_pattern' for parameter in parameters):
            named = set()
            for parameter in parameters:
                target = parameter if parameter.type == 'identifier' else parameter.child_by_field_name('name')
                if target is None and parameter.named_children:
                    target = parameter.named_children[0]
                if target is not None:
                    named.add(target.text)
            collectors[node.child_by_field_name('name').text] = named
    return collectors


# Tells whether a `dict(...)` call builds an exec namespace such as `self.ns`.
def namespace_assignment(node, namespaces):
    parent = node.parent
    if parent is None or parent.type != 'assignment':
        return False
    return parent.child_by_field_name('left').text in namespaces


# Expressions used as module globals: `exec(code, namespace)` and `X = f.__globals__`.
def namespaces(root):
    found = set()
    for node in walk(root):
        if node.type == 'call' and node.child_by_field_name('function').text == b'exec':
            arguments = node.child_by_field_name('arguments').named_children
            if len(arguments) >= 2:
                found.add(arguments[1].text)
        elif node.type == 'assignment':
            right = node.child_by_field_name('right')
            if right is not None and right.text.endswith(b'.__globals__'):
                found.add(node.child_by_field_name('left').text)
    return found


# Strings that name identifiers: reflection, mock patches, argparse destinations and functions.
def python_reference_edits(source, names, functions=frozenset()):
    root = parser('python').parse(source).root_node
    spaces = namespaces(root)
    for node in walk(root):
        if node.type == 'string' and node.parent is not None and (
            function_reference(node, functions) or namespace_key(node, spaces)
        ):
            yield from string_edit(node, names, dotted=False)
        if node.type != 'call':
            continue
        function = node.child_by_field_name('function').text
        arguments = node.child_by_field_name('arguments')
        if arguments.type != 'argument_list':
            continue
        positional = [child for child in arguments.named_children if child.type != 'keyword_argument']
        if function in REFLECTION or function in PATCH_OBJECTS or function.endswith(b'.setattr'):
            if len(positional) >= 2:
                yield from string_edit(positional[1], names, dotted=False)
        elif function in PATCHERS and positional:
            yield from string_edit(positional[0], names, dotted=True)
        elif function.endswith(b'.add_argument'):
            yield from argument_edits(arguments, positional, names)
        elif function.endswith(b'.add_subparsers') or function.endswith(b'.add_argument_group'):
            yield from keyword_string_edits(arguments, b'dest', names)


# Tells whether a string names a function: in a set made only of function names or a `.name` comparison.
def function_reference(node, functions):
    content = string_content(node)
    if content is None or content.text.decode() not in functions:
        return False
    parent = node.parent
    if parent.type == 'set':
        elements = [string_content(child) for child in parent.named_children]
        return all(element is not None and element.text.decode() in functions for element in elements)
    if parent.type == 'comparison_operator':
        return any(child.type == 'attribute' and child.text.endswith(b'.name') for child in parent.named_children)
    return False


# Tells whether a string is a key of a namespace: `space['name']` or `space = {'name': ...}`.
def namespace_key(node, spaces):
    parent = node.parent
    if parent.type == 'subscript':
        return parent.child_by_field_name('value').text in spaces
    if parent.type != 'pair' or parent.child_by_field_name('key') != node:
        return False
    assignment = parent.parent.parent
    return assignment is not None and assignment.type == 'assignment' and (
        assignment.child_by_field_name('left').text in spaces
    )


# Functions defined in the tracked Python files and in Python embedded in Bash.
@cache
def script_functions():
    functions = set()
    for path in tracked_sources():
        if path.suffix == '.py':
            functions.update(function_names(Path(path).read_bytes()))
        elif path.suffix == '.sh':
            source = Path(path).read_bytes()
            for language, start, end in embedded_regions(source):
                if language == 'python':
                    functions.update(function_names(source[start:end]))
    return frozenset(functions)


# Names of every function defined in Python code.
def function_names(source):
    for node in walk(parser('python').parse(source).root_node):
        if node.type == 'function_definition':
            yield node.child_by_field_name('name').text.decode()


# Replaces a plain string literal whose contents (or last dotted part) is a renamed name.
def string_edit(node, names, dotted):
    content = string_content(node)
    if content is None:
        return
    text = content.text.decode()
    if dotted:
        prefix, _, last = text.rpartition('.')
        if last in names:
            yield content.end_byte - len(last.encode()), content.end_byte, names[last]
    elif text in names:
        yield content.start_byte, content.end_byte, names[text]


# The single content node of a simple string literal.
def string_content(node):
    if node.type != 'string':
        return None
    parts = [child for child in node.named_children if child.type == 'string_content']
    others = [child for child in node.named_children if child.type not in {'string_start', 'string_end', 'string_content'}]
    if len(parts) != 1 or others:
        return None
    return parts[0]


# Translates `dest='...'` keyword strings.
def keyword_string_edits(arguments, keyword, names):
    for argument in arguments.named_children:
        if argument.type == 'keyword_argument' and argument.child_by_field_name('name').text == keyword:
            yield from string_edit(argument.child_by_field_name('value'), names, dotted=False)


# Keeps the command-line flag and points its destination at the English attribute.
def argument_edits(arguments, positional, names):
    keywords = {argument.child_by_field_name('name').text for argument in arguments.named_children
                if argument.type == 'keyword_argument'}
    if b'dest' in keywords:
        yield from keyword_string_edits(arguments, b'dest', names)
        return
    flags = [string_content(node) for node in positional]
    if not flags or any(flag is None for flag in flags):
        return
    texts = [flag.text.decode() for flag in flags]
    long_flags = [text for text in texts if text.startswith('--')]
    if long_flags:
        destination = long_flags[0][2:].replace('-', '_')
    elif texts[0].startswith('-'):
        destination = texts[0].lstrip('-').replace('-', '_')
    else:
        if texts[0] in names:
            yield flags[0].start_byte, flags[0].end_byte, names[texts[0]]
            if b'metavar' not in keywords:
                yield insertion(arguments, f"metavar='{texts[0]}'")
        return
    if destination in names:
        yield insertion(arguments, f"dest='{names[destination]}'")


# Appends a keyword argument before the closing parenthesis.
def insertion(arguments, text):
    end = arguments.end_byte - 1
    before = arguments.text[:-1].rstrip()
    if before.endswith(b'('):
        return end, end, text
    if before.endswith(b','):
        return end, end, ' ' + text
    return end, end, ', ' + text


# Renamed compound identifiers mentioned in comments, such as `# fin de esperar_archivo`.
def comment_edits(language, source, names):
    for node in walk(parser(language).parse(source).root_node):
        if node.type != 'comment':
            continue
        for match in COMMENT_NAME.finditer(node.text.decode()):
            name = match[0]
            if '_' in name.strip('_') and name in names:
                start = node.start_byte + len(node.text.decode()[:match.start()].encode())
                yield start, start + len(name.encode()), names[name]
