"""Bounded reading of /proc/PID/stat and the CPU that a process used."""

from typing import NamedTuple

MAX_STAT_BYTES = 64 * 1024


class StatProcess(NamedTuple):
    pid: int
    current_status: str
    utime: int
    stime: int
    starttime: int


def analyze_stat(spoken_text: str, pid_expected: int) -> StatProcess:
    """Reads the needed fields of proc stat. A wrong input is a ValueError."""
    if not isinstance(spoken_text, str) or len(spoken_text.encode("utf-8")) > MAX_STAT_BYTES:
        raise ValueError("stat out of bounds")
    if pid_expected <= 0 or "\x00" in spoken_text:
        raise ValueError("invalid pid or content")
    opening = spoken_text.find(" (")
    close_out = spoken_text.rfind(")")
    if opening <= 0 or close_out <= opening + 1:
        raise ValueError("invalid format of stat")
    try:
        pid = int(spoken_text[:opening])
    except ValueError as error:
        raise ValueError("invalid pid") from error
    if pid != pid_expected:
        raise ValueError("another pid")
    data_fields = spoken_text[close_out + 1 :].split()
    if len(data_fields) < 20:
        raise ValueError("stat is cut short")
    current_status = data_fields[0]
    if current_status not in set("RSDZTtXxKWPI") or len(current_status) != 1:
        raise ValueError("invalid state")
    try:
        utime, stime, starttime = int(data_fields[11]), int(data_fields[12]), int(data_fields[19])
    except ValueError as error:
        raise ValueError("invalid counter of stat") from error
    if min(utime, stime, starttime) < 0:
        raise ValueError("negative counter of stat")
    return StatProcess(pid, current_status, utime, stime, starttime)


def delta_cpu(
    before: StatProcess, after: StatProcess, elapsed_ns: int, clk_tck: int
) -> dict[str, float]:
    """Gives back the percentage of a core, the times and the largest error of quantization."""
    if before.current_status in "ZXx" or after.current_status in "ZXx":
        raise ValueError("the process ended")
    if before.pid != after.pid or before.starttime != after.starttime:
        raise ValueError("the process was recycled")
    if after.utime < before.utime or after.stime < before.stime or elapsed_ns <= 0 or clk_tck <= 0:
        raise ValueError("invalid delta or resolution")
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
