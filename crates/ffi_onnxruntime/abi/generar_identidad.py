#!/usr/bin/env python3
"""Genera un grafo ONNX Identity autocontenido, con un tensor float[1].

Números de campo de https://github.com/onnx/onnx/blob/v1.23.2/onnx/onnx.proto3.
Usa IR 8 y opset 13 del dominio ONNX predeterminado.
"""

import sys
from pathlib import Path


def varint(input_value: int) -> bytes:
    outcome = bytearray()
    while input_value > 127:
        outcome.append((input_value & 127) | 128)
        input_value >>= 7
    outcome.append(input_value)
    return bytes(outcome)


def integer(data_field: int, input_value: int) -> bytes:
    return varint(data_field << 3) + varint(input_value)


def correspondence(data_field: int, payload: bytes) -> bytes:
    return varint((data_field << 3) | 2) + varint(len(payload)) + payload


def information_tensor(object_name: bytes) -> bytes:
    dimension = correspondence(1, integer(1, 1))
    tensor = integer(1, 1) + correspondence(2, dimension)
    type_data = correspondence(1, tensor)
    return correspondence(1, object_name) + correspondence(2, type_data)


def model_identity() -> bytes:
    node = correspondence(1, b"entrada") + correspondence(2, b"salida")
    node += correspondence(4, b"Identity")
    object_graph = correspondence(1, node) + correspondence(2, b"identidad")
    object_graph += correspondence(11, information_tensor(b"entrada"))
    object_graph += correspondence(12, information_tensor(b"salida"))
    return integer(1, 8) + correspondence(7, object_graph) + correspondence(8, integer(2, 13))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("uso: generar_identidad.py salida.onnx")
    Path(sys.argv[1]).write_bytes(model_identity())
