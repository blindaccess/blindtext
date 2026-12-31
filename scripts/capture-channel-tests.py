#!/usr/bin/env python3
"""Prueba el diagnóstico IPC del helper con un lector simulado, sin teclados."""

import argparse
import json
import socket
import struct
import subprocess
import tempfile
import time
from pathlib import Path
from typing import Any

SESSION_CONTEXT = bytes(range(16))


def plot(
    value_type: int = 2,
    session: bytes = SESSION_CONTEXT,
    version: int = 1,
    reserved: bytes = bytes(4),
) -> bytes:
    return struct.pack("<4sHHI16s4s", b"BTKC", version, value_type, 0, session, reserved)


def receive_exact(connection: socket.socket, quantity: int) -> bytes:
    data = bytearray()
    while len(data) < quantity:
        block_segment = connection.recv(quantity - len(data))
        if not block_segment:
            raise RuntimeError("El helper cerró antes de terminar el saludo")
        data.extend(block_segment)
    return bytes(data)


# Inspect the isolated child after the greeting and before sending any reply.
def verify_channel_limits(procedure: subprocess.Popen[bytes]) -> None:
    process = Path("/proc") / str(procedure.pid)
    status = (process / "status").read_text().splitlines()
    if not any(line.split() == ["NoNewPrivs:", "1"] for line in status):
        raise RuntimeError("The helper can still gain privileges")
    limits = (process / "limits").read_text().splitlines()
    if not any(line.split()[:5] == ["Max", "open", "files", "1", "1"] for line in limits):
        raise RuntimeError("Unexpected helper descriptor limits")


def use_case(
    binary: Path,
    object_name: str,
    response: bytes | None,
    anticipated: int,
    break_into_segments: bool = False,
) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="blindtext-canal-") as directory:
        file_path = str(Path(directory) / "lector.sock")
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server:
            server.bind(file_path)
            server.listen(1)
            server.settimeout(4)
            procedure = subprocess.Popen(
                [str(binary), "--comprobar-canal", file_path, SESSION_CONTEXT.hex()],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                connection, _ = server.accept()
                with connection:
                    connection.settimeout(4)
                    delivered_value = receive_exact(connection, 32)
                    if delivered_value != plot(value_type=1):
                        raise RuntimeError(
                            f"{object_name}: saludo diferente de los 32 bytes previstos"
                        )
                    verify_channel_limits(procedure)
                    if response is None:
                        # The process must expire its deadline without needing the reader to close.
                        output_result, faults = procedure.communicate(timeout=5)
                    else:
                        if break_into_segments:
                            connection.sendall(response[:3])
                            time.sleep(0.02)
                            connection.sendall(response[3:])
                        else:
                            connection.sendall(response)
                        connection.shutdown(socket.SHUT_WR)
                        output_result, faults = procedure.communicate(timeout=5)
                if procedure.returncode != anticipated:
                    raise RuntimeError(
                        f"{object_name}: salida {procedure.returncode}, se esperaba "
                        f"{anticipated}; {faults!r}"
                    )
                if output_result or faults:
                    raise RuntimeError(f"{object_name}: el helper interno produjo texto inesperado")
                return {"caso": object_name, "codigo": procedure.returncode}
            finally:
                if procedure.poll() is None:
                    procedure.kill()
                    procedure.communicate(timeout=2)


def arguments_invalid(binary: Path) -> list[Any]:
    results = []
    for object_name, call_arguments in [
        ("sin_argumentos", []),
        ("sesion_invalida", ["--comprobar-canal", "/no-existe", "z" * 32]),
        ("argumento_sobrante", ["--comprobar-canal", "/no-existe", SESSION_CONTEXT.hex(), "extra"]),
    ]:
        procedure = subprocess.run(
            [str(binary), *call_arguments], capture_output=True, timeout=5, check=False
        )
        if procedure.returncode != 2 or procedure.stdout or procedure.stderr:
            raise RuntimeError(f"{object_name}: contrato de argumentos incumplido")
        results.append({"caso": object_name, "codigo": procedure.returncode})
    return results


def execute() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, metavar="binario")
    call_arguments = parser.parse_args()
    binary = call_arguments.binary.resolve(strict=True)
    startup_state = time.monotonic()
    results = arguments_invalid(binary)
    results.extend(
        [
            use_case(binary, "saludo", plot(), 0),
            use_case(binary, "respuesta_fragmentada", plot(), 0, break_into_segments=True),
            use_case(binary, "sesion_distinta", plot(session=bytes(reversed(SESSION_CONTEXT))), 4),
            use_case(binary, "version_distinta", plot(version=2), 4),
            use_case(binary, "reservados_no_nulos", plot(reserved=bytes([1, 0, 0, 0])), 4),
            use_case(binary, "tipo_invalido", plot(value_type=99), 4),
            use_case(binary, "cierre_sin_respuesta", b"", 3),
            use_case(binary, "cierre_parcial", plot()[:8], 3),
            use_case(binary, "lector_sin_respuesta", None, 3),
        ]
    )
    with tempfile.TemporaryDirectory(prefix="blindtext-ausente-") as directory:
        procedure = subprocess.run(
            [
                str(binary),
                "--comprobar-canal",
                str(Path(directory) / "ausente.sock"),
                SESSION_CONTEXT.hex(),
            ],
            capture_output=True,
            timeout=5,
            check=False,
        )
        if procedure.returncode != 3 or procedure.stdout or procedure.stderr:
            raise RuntimeError("servidor_ausente: contrato de transporte incumplido")
        results.append({"caso": "servidor_ausente", "codigo": procedure.returncode})
    print(
        json.dumps(
            {"casos": results, "duracion_segundos": round(time.monotonic() - startup_state, 3)},
            ensure_ascii=False,
        )
    )
    print(f"Canal del helper: {len(results)} escenarios aprobados; sin abrir ni capturar teclados.")


if __name__ == "__main__":
    execute()
