"""Testigos GDB para un proceso propio Linux con ABI SysV x86-64."""

import json

import gdb


def cadena_utf8(direccion: int) -> str:
    memoria = gdb.selected_inferior()
    datos = bytearray()
    for desplazamiento in range(4097):
        byte = memoria.read_memory(direccion + desplazamiento, 1).tobytes()[0]
        if byte == 0:
            return datos.decode("utf-8")
        datos.append(byte)
    raise gdb.GdbError("cadena sin terminador dentro del límite")


class Llamada(gdb.Breakpoint):
    def __init__(self, simbolo: str, operacion: str) -> None:
        super().__init__(simbolo)
        self.operacion = operacion

    def stop(self) -> bool:
        arquitectura = gdb.selected_frame().architecture().name()
        if arquitectura != "i386:x86-64":
            raise gdb.GdbError("sonda limitada a ABI SysV x86-64")
        direccion = int(gdb.parse_and_eval("$rdi"))
        registro = {
            "operacion": self.operacion,
            "texto": cadena_utf8(direccion),
            "hilo": gdb.selected_thread().name,
        }
        print("BT_CALL " + json.dumps(registro, ensure_ascii=True), flush=True)
        return False


def preparar() -> None:
    gdb.execute("set pagination off")
    gdb.execute("set confirm off")
    gdb.execute("set language c")
    gdb.execute("set breakpoint pending on")


def ejecutar() -> None:
    """Falla si el inferior se detiene por señal o termina con error."""
    gdb.execute("run")
    try:
        codigo = int(gdb.parse_and_eval("$_exitcode"))
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        print("BT_TRACE_ERROR " + str(error), flush=True)
        gdb.execute("quit 1")
    if codigo != 0:
        gdb.execute("quit 1")
    print("BT_PROCESS_EXIT 0", flush=True)
