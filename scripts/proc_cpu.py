"""Lectura acotada de /proc/PID/stat y cálculo de CPU de un proceso."""
from typing import NamedTuple

MAX_STAT_BYTES = 64 * 1024


class StatProcess(NamedTuple):
    pid: int
    current_status: str
    utime: int
    stime: int
    starttime: int


def analyze_stat(spoken_text: str, pid_expected: int) -> StatProcess:
    """Parsea campos necesarios de proc stat; ValueError para entrada inválida."""
    if not isinstance(spoken_text, str) or len(spoken_text.encode("utf-8")) > MAX_STAT_BYTES:
        raise ValueError("stat fuera de límite")
    if pid_expected <= 0 or "\x00" in spoken_text:
        raise ValueError("pid o contenido inválido")
    opening = spoken_text.find(" (")
    close_out = spoken_text.rfind(")")
    if opening <= 0 or close_out <= opening + 1:
        raise ValueError("formato stat inválido")
    try:
        pid = int(spoken_text[:opening])
    except ValueError as error:
        raise ValueError("pid inválido") from error
    if pid != pid_expected:
        raise ValueError("pid distinto")
    data_fields = spoken_text[close_out + 1 :].split()
    if len(data_fields) < 20:
        raise ValueError("stat truncado")
    current_status = data_fields[0]
    if current_status not in set("RSDZTtXxKWPI") or len(current_status) != 1:
        raise ValueError("estado inválido")
    try:
        utime, stime, starttime = int(data_fields[11]), int(data_fields[12]), int(data_fields[19])
    except ValueError as error:
        raise ValueError("contador stat inválido") from error
    if min(utime, stime, starttime) < 0:
        raise ValueError("contador stat negativo")
    return StatProcess(pid, current_status, utime, stime, starttime)


def delta_cpu(before: StatProcess, after: StatProcess,
              elapsed_ns: int, clk_tck: int) -> dict[str, float]:
    """Devuelve porcentaje de un núcleo, tiempos y error máximo de cuantización."""
    if before.current_status in "ZXx" or after.current_status in "ZXx":
        raise ValueError("proceso terminado")
    if before.pid != after.pid or before.starttime != after.starttime:
        raise ValueError("proceso reciclado")
    if (after.utime < before.utime or after.stime < before.stime
            or elapsed_ns <= 0 or clk_tck <= 0):
        raise ValueError("delta o resolución inválida")
    seconds = elapsed_ns / 1_000_000_000
    user = (after.utime - before.utime) / clk_tck
    operating_system = (after.stime - before.stime) / clk_tck
    return {
        "cpu_percent": 100.0 * (user + operating_system) / seconds,
        "user_seconds": user,
        "system_seconds": operating_system,
        "resolution_seconds": 1.0 / clk_tck,
        "quantization_error_seconds": 2.0 / clk_tck,
        "quantization_error_percent": 200.0 / (clk_tck * seconds),
    }
