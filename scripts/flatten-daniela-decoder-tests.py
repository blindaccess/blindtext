"""Test the flat decoder with a small graph, without the onnx package or the voice."""

import hashlib
import os
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

SCRIPT = Path(__file__).with_name("flatten-daniela-decoder.py")
TOOL = runpy.run_path(str(SCRIPT))
read, write, texts, integers = (
    TOOL[name] for name in ("read_message", "write_message", "texts", "integers")
)


def attribute(name: str, *values: int) -> bytes:
    return write([(1, 2, name.encode()), *((8, 0, value) for value in values), (20, 0, 7)])


def node(operation: str, inputs: list[str], output: str, *attributes: bytes) -> bytes:
    return write(
        [
            *((1, 2, name.encode()) for name in inputs),
            (2, 2, output.encode()),
            (4, 2, operation.encode()),
            *((5, 2, value) for value in attributes),
        ]
    )


def tensor(name: str, *dimensions: int) -> bytes:
    return write(
        [
            *((1, 0, value) for value in dimensions),
            (2, 0, 1),
            (8, 2, name.encode()),
            (9, 2, b"\0" * 4),
        ]
    )


# A decoder with one operation of each kind that Daniela uses.
def decoder(
    kernel: tuple[Any, ...] = (5,), last: str = "Unsqueeze", activation: str = "LeakyRelu"
) -> bytes:
    nodes = [
        node(
            "Conv",
            ["z", "weight", "bias"],
            "a",
            attribute("kernel_shape", *kernel),
            attribute("dilations", 3),
            attribute("strides", 1),
            attribute("pads", 6, 7),
            attribute("group", 1),
        ),
        node(activation, ["a"], "b"),
        node("ConvTranspose", ["b", "up"], "c", attribute("strides", 8)),
        node("Constant", [], "three"),
        node("Div", ["c", "three"], "d"),
        node("Add", ["d", "d"], "e"),
        node("Tanh", ["e"], "wave"),
        node("Constant", [], "axes"),
        node(last, ["wave", "axes"], "output"),
    ]
    graph = [
        *((1, 2, value) for value in nodes),
        (2, 2, b"decoder"),
        (5, 2, tensor("weight", 4, 2, 5)),
        (5, 2, tensor("bias", 4)),
        (5, 2, tensor("up", 4, 2, 16)),
        (11, 2, b"input"),
        (12, 2, b"result"),
        (13, 2, b"old shape"),
    ]
    return write([(1, 0, 8), (7, 2, write(graph)), (8, 2, b"opset")])


class FlatDecoderTests(unittest.TestCase):
    # Every convolution gains a height of one and everything else stays.
    def test_only_the_new_axis_changes(self) -> None:
        model = read(TOOL["flatten"](decoder()))
        self.assertEqual([field[0] for field in model], [1, 7, 8])
        graph = read(model[1][2])
        nodes = [read(value) for field, _, value in graph if field == 1]
        self.assertEqual(
            [texts(entry, 4)[0] for entry in nodes],
            ["Unsqueeze", "Conv", "LeakyRelu", "ConvTranspose", "Constant", "Div", "Add", "Tanh"],
        )
        self.assertEqual((texts(nodes[0], 1), texts(nodes[0], 2)), (["z", "flat_axis"], ["z_flat"]))
        self.assertEqual(texts(nodes[1], 1), ["z_flat", "weight", "bias"])
        self.assertEqual(texts(nodes[-1], 2), ["output"])
        attributes = {
            texts(entry, 1)[0]: integers(entry, 8)
            for entry in (read(value) for field, _, value in nodes[1] if field == 5)
        }
        self.assertEqual(
            attributes,
            {
                "kernel_shape": [1, 5],
                "dilations": [1, 3],
                "strides": [1, 1],
                "pads": [0, 6, 0, 7],
                "group": [1],
            },
        )
        tensors = {
            texts(entry, 8)[0]: integers(entry, 1)
            for entry in (read(value) for field, _, value in graph if field == 5)
        }
        self.assertEqual(
            tensors, {"flat_axis": [1], "weight": [4, 2, 1, 5], "bias": [4], "up": [4, 2, 1, 16]}
        )
        self.assertEqual(
            [value for field, _, value in graph if field in (11, 12, 13)], [b"input", b"result"]
        )

    # A graph with another shape would sound wrong instead of failing.
    def test_other_graphs_are_rejected(self) -> None:
        for changes in ({"kernel": (5, 5)}, {"last": "Squeeze"}, {"activation": "Softmax"}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                TOOL["flatten"](decoder(**changes))
        with self.assertRaises(ValueError):
            TOOL["flatten"](TOOL["flatten"](decoder()))
        with self.assertRaises((ValueError, IndexError)):
            TOOL["flatten"](decoder()[:-9])

    # Neither a pipe that nobody writes to nor a huge file is read whole.
    def test_only_a_file_of_a_sensible_size_is_read(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            pipe, huge, flat = (Path(folder) / name for name in ("pipe", "huge", "flat"))
            os.mkfifo(pipe)
            with huge.open("wb") as output:
                output.truncate(TOOL["MAXIMUM_SIZE"] + 1)
            flat.write_text("before")
            for source, said in ((pipe, "is not a file"), (huge, "has more than")):
                with self.subTest(source=source):
                    result = subprocess.run(
                        [sys.executable, "-I", str(SCRIPT), str(source), str(flat)],
                        capture_output=True,
                        text=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertEqual(result.returncode, 1)
                    self.assertIn(said, result.stderr)
                    self.assertEqual(flat.read_text(), "before")

    # Only the known file is converted, and the destination is never left half written.
    def test_the_command_only_accepts_the_known_decoder(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            source, destination = Path(folder) / "source.onnx", Path(folder) / "flat.onnx"
            source.write_bytes(decoder())
            result = subprocess.run(
                [sys.executable, "-I", str(SCRIPT), str(source), str(destination)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("not the split decoder", result.stderr)
            self.assertEqual([path.name for path in Path(folder).iterdir()], ["source.onnx"])
            known = TOOL["convert"].__globals__
            flat = TOOL["flatten"](decoder())
            known |= {
                "SPLIT_SHA": hashlib.sha256(decoder()).hexdigest(),
                "FLAT_SHA": hashlib.sha256(flat).hexdigest(),
            }
            TOOL["convert"](source, destination)
            self.assertEqual(destination.read_bytes(), flat)
            TOOL["convert"](destination, source)
            self.assertEqual(source.read_bytes(), flat)


if __name__ == "__main__":
    unittest.main()
