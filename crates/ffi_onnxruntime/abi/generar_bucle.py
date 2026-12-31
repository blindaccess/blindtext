#!/usr/bin/env python3
"""Genera un Loop ONNX finito que cambia el signo de un escalar en cada vuelta."""

import sys
from pathlib import Path

from generar_identidad import correspondence, integer


def scale_up(object_name: bytes, value_type: int) -> bytes:
    tensor = integer(1, value_type) + correspondence(2, b"")
    return correspondence(1, object_name) + correspondence(2, correspondence(1, tensor))


def node(operation: bytes, entries: list[bytes], output_result: bytes) -> bytes:
    payload = b"".join(correspondence(1, input_entry) for input_entry in entries)
    return payload + correspondence(2, output_result) + correspondence(4, operation)


def model_loop() -> bytes:
    message_body = correspondence(1, node(b"Identity", [b"seguir"], b"siguiente"))
    message_body += correspondence(1, node(b"Neg", [b"valor"], b"negado"))
    message_body += correspondence(2, b"paso")
    message_body += correspondence(11, scale_up(b"indice", 7))
    message_body += correspondence(11, scale_up(b"seguir", 9))
    message_body += correspondence(11, scale_up(b"valor", 1))
    message_body += correspondence(12, scale_up(b"siguiente", 9))
    message_body += correspondence(12, scale_up(b"negado", 1))
    attribute_field = correspondence(1, b"body") + correspondence(6, message_body) + integer(20, 5)
    iteration_loop = node(b"Loop", [b"vueltas", b"", b"inicial"], b"salida")
    iteration_loop += correspondence(3, b"bucle_de_prueba") + correspondence(5, attribute_field)
    object_graph = correspondence(1, iteration_loop) + correspondence(2, b"cancelacion")
    object_graph += correspondence(11, scale_up(b"vueltas", 7))
    object_graph += correspondence(11, scale_up(b"inicial", 1))
    object_graph += correspondence(12, scale_up(b"salida", 1))
    return integer(1, 8) + correspondence(7, object_graph) + correspondence(8, integer(2, 13))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("uso: generar_bucle.py salida.onnx")
    Path(sys.argv[1]).write_bytes(model_loop())
