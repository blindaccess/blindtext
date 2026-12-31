"""Rewrite Daniela's decoder with two-dimensional operations of height one.

The values do not change, and the reader accepts either file. Graphics cards and the
processor kernels of ONNX Runtime keep their fast paths for four-dimensional tensors.
It reads the few protobuf messages that it needs, without the onnx package.
"""

import argparse
import hashlib
import sys
import tempfile
from pathlib import Path
from typing import Any

# Also when Python is told to leave out the folder of the script.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from plain_files import read_plain  # its folder is put before

# The decoder that split-daniela.py publishes and the result of this rewrite.
SPLIT_SHA = "66d1d491a2539911c4ba7fef1c68a8acb58d185e88f2d69481a44d49b397c87a"
FLAT_SHA = "2ede52b421a2b1aaa6e4be60dfc1b23ac3d46a7e5a33d4341f6955daffee24e1"

# Much more than what either of them takes.
MAXIMUM_SIZE = 256 << 20

VARINT, LENGTH = 0, 2
FIXED_SIZES = {1: 8, 5: 4}
# Field numbers of the messages in onnx.proto.
MODEL_GRAPH = 7
GRAPH_NODE, GRAPH_INITIALIZER, GRAPH_VALUE_INFO = 1, 5, 13
NODE_INPUT, NODE_OUTPUT, NODE_NAME, NODE_OPERATION, NODE_ATTRIBUTE = 1, 2, 3, 4, 5
ATTRIBUTE_NAME, ATTRIBUTE_INTEGERS, ATTRIBUTE_TYPE = 1, 8, 20
TENSOR_DIMENSIONS, TENSOR_TYPE, TENSOR_INT64, TENSOR_NAME = 1, 2, 7, 8
TYPE_INTEGERS = TYPE_INT64 = 7

ELEMENTWISE = {"Add", "Div", "LeakyRelu"}
CONVOLUTIONS = {"Conv", "ConvTranspose"}
# What each attribute of a convolution says about the new axis.
HEIGHT = {"kernel_shape": 1, "dilations": 1, "strides": 1, "pads": 0}


class UnexpectedGraph(ValueError):
    """The graph is not a decoder that this rewrite understands."""


def read_varint(data: bytes, at: int) -> tuple[Any, Any]:
    value = shift = 0
    while True:
        byte = data[at]
        at += 1
        value |= (byte & 0x7F) << shift
        if byte < 0x80:
            return value, at
        shift += 7


def write_varint(value: int) -> bytes:
    output = bytearray()
    while value > 0x7F:
        output.append(value & 0x7F | 0x80)
        value >>= 7
    output.append(value)
    return bytes(output)


# Split a message into its fields (number, wire type, value), in order.
def read_message(data: bytes) -> list[Any]:
    at, fields = 0, []
    while at < len(data):
        key, at = read_varint(data, at)
        kind = key & 7
        if kind == VARINT:
            value, at = read_varint(data, at)
        else:
            size, at = read_varint(data, at) if kind == LENGTH else (FIXED_SIZES[kind], at)
            value, at = data[at : at + size], at + size
            if len(value) != size:
                raise UnexpectedGraph("the file is cut")
        fields.append((key >> 3, kind, value))
    return fields


def write_message(fields: list[Any]) -> bytes:
    parts = []
    for number, kind, value in fields:
        parts.append(write_varint(number << 3 | kind))
        if kind == VARINT:
            parts.append(write_varint(value))
            continue
        if kind == LENGTH:
            parts.append(write_varint(len(value)))
        parts.append(value)
    return b"".join(parts)


def texts(fields: list[Any], number: int) -> list[str]:
    return [value.decode() for field, _, value in fields if field == number]


# Repeated integers come one by one or packed in a block.
def integers(fields: list[Any], number: int) -> list[Any]:
    values = []
    for field, kind, value in fields:
        if field != number:
            continue
        at = 0
        while kind == LENGTH and at < len(value):
            item, at = read_varint(value, at)
            values.append(item)
        if kind == VARINT:
            values.append(value)
    return values


# Add the height to an attribute of a convolution.
def flat_attribute(data: bytes) -> bytes:
    attribute = read_message(data)
    name = texts(attribute, ATTRIBUTE_NAME)[0]
    if name not in HEIGHT:
        return data
    values = integers(attribute, ATTRIBUTE_INTEGERS)
    height = HEIGHT[name]
    if len(values) != (2 if name == "pads" else 1):
        raise UnexpectedGraph(f"{name} is not one-dimensional")
    # The pads list the start of every axis and then the end.
    values = [axis for value in values for axis in (height, value)]
    return write_message(
        [
            (ATTRIBUTE_NAME, LENGTH, name.encode()),
            *((ATTRIBUTE_INTEGERS, VARINT, value) for value in values),
            (ATTRIBUTE_TYPE, VARINT, TYPE_INTEGERS),
        ]
    )


# Turn the weights [output, input, width] into [output, input, 1, width].
def flat_weights(tensor: list[Any]) -> list[Any]:
    dimensions = integers(tensor, TENSOR_DIMENSIONS)
    if len(dimensions) != 3:
        raise UnexpectedGraph("the weights of a convolution are not one-dimensional")
    dimensions.insert(2, 1)
    others = [field for field in tensor if field[0] != TENSOR_DIMENSIONS]
    return [*((TENSOR_DIMENSIONS, VARINT, value) for value in dimensions), *others]


def rename(node: list[Any], number: int, old: str, new: str) -> list[tuple[Any, Any, Any]]:
    return [
        (field, kind, new.encode() if (field, value) == (number, old.encode()) else value)
        for field, kind, value in node
    ]


# Rewrite the nodes and collect the names of the weights that need another axis.
def flat_nodes(nodes: list[list[Any]], entry: str, output: str) -> tuple[Any, list[Any]]:
    weights, result, last = set(), [], None
    for node in nodes:
        operation = texts(node, NODE_OPERATION)[0]
        if operation == "Constant":
            result.append(node)
            continue
        if last is not None:
            # The original adds here the axis that the flat tensors already have.
            if (
                operation != "Unsqueeze"
                or texts(node, NODE_INPUT)[0] != last
                or texts(node, NODE_OUTPUT) != [output]
            ):
                raise UnexpectedGraph("the end of the decoder is not the expected one")
            last = output
            continue
        if operation in CONVOLUTIONS:
            weights.add(texts(node, NODE_INPUT)[1])
            node = [
                (field, kind, flat_attribute(value) if field == NODE_ATTRIBUTE else value)
                for field, kind, value in node
            ]
        elif operation == "Tanh":
            last = texts(node, NODE_OUTPUT)[0]
            node = rename(node, NODE_OUTPUT, last, output)
        elif operation not in ELEMENTWISE:
            raise UnexpectedGraph(f"unknown operation {operation}")
        result.append(rename(node, NODE_INPUT, entry, f"{entry}_flat"))
    if last != output:
        raise UnexpectedGraph("the decoder has no end")
    used = {name for node in result for name in texts(node, NODE_INPUT)} | {output}
    return weights, [node for node in result if used & set(texts(node, NODE_OUTPUT))]


# The node that gives the input its new axis, and the constant with the position of the axis.
def flat_entry(entry: str) -> tuple[Any, Any]:
    node = [
        (NODE_INPUT, LENGTH, entry.encode()),
        (NODE_INPUT, LENGTH, b"flat_axis"),
        (NODE_OUTPUT, LENGTH, f"{entry}_flat".encode()),
        (NODE_NAME, LENGTH, b"flatten"),
        (NODE_OPERATION, LENGTH, b"Unsqueeze"),
    ]
    axis = [
        (TENSOR_DIMENSIONS, VARINT, 1),
        (TENSOR_TYPE, VARINT, TYPE_INT64),
        (TENSOR_INT64, VARINT, 2),
        (TENSOR_NAME, LENGTH, b"flat_axis"),
    ]
    return node, axis


def flatten(data: bytes, entry: str = "z", output: str = "output") -> bytes:
    """Return the same model with flat operations, and the same input and output."""
    model = read_message(data)
    graph = read_message(next(value for field, _, value in model if field == MODEL_GRAPH))
    nodes = [read_message(value) for field, _, value in graph if field == GRAPH_NODE]
    weights, nodes = flat_nodes(nodes, entry, output)
    used = {name for node in nodes for name in texts(node, NODE_INPUT)}
    node, axis = flat_entry(entry)
    tensors = [axis]
    for field, _, value in graph:
        if field == GRAPH_INITIALIZER:
            tensor = read_message(value)
            name = texts(tensor, TENSOR_NAME)[0]
            if name in used:
                tensors.append(flat_weights(tensor) if name in weights else tensor)
    # The shapes of the intermediate values are optional and no longer true.
    replaced = {GRAPH_NODE, GRAPH_INITIALIZER, GRAPH_VALUE_INFO}
    flat = write_message(
        [
            *((GRAPH_NODE, LENGTH, write_message(node)) for node in [node, *nodes]),
            *((GRAPH_INITIALIZER, LENGTH, write_message(tensor)) for tensor in tensors),
            *(field for field in graph if field[0] not in replaced),
        ]
    )
    return write_message(
        [(field, kind, flat if field == MODEL_GRAPH else value) for field, kind, value in model]
    )


# Convert the known decoder, or keep one that is already flat.
def convert(source: Path, destination: Path) -> None:
    data = read_plain(source, MAXIMUM_SIZE)
    if hashlib.sha256(data).hexdigest() == SPLIT_SHA:
        data = flatten(data)
    if hashlib.sha256(data).hexdigest() != FLAT_SHA:
        raise UnexpectedGraph("this file is not the split decoder of Daniela High")
    # The name of the temporary file is of nobody else.
    with tempfile.NamedTemporaryFile(
        dir=destination.parent, prefix=f".{destination.name}.", delete=False
    ) as file:
        temporary = Path(file.name)
        try:
            file.write(data)
            file.flush()
            temporary.chmod(0o644)
            temporary.replace(destination)
        except BaseException:
            temporary.unlink(missing_ok=True)
            raise


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        convert(args.source, args.destination)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
