"""Parser of the time samples of the PipeWire callback."""

import itertools
import json
import re
import sys
from pathlib import Path

MAX_BYTES = 64 * 1024
PATTERN = re.compile(
    r"tiempo nativo ciclo (?P<ciclo>[12]) indice (?P<indice>[1-5]) "
    r"now (?P<now>\d+) num (?P<num>\d+) denom (?P<denom>\d+) "
    r"ticks (?P<ticks>\d+) delay (?P<delay>-?\d+) queued (?P<queued>\d+) "
    r"buffered (?P<buffered>\d+) queued_buffers (?P<queued_buffers>\d+) "
    r"avail_buffers (?P<avail_buffers>\d+) size (?P<size>\d+)"
)


# The numbers of a line, if they fit in the fields of PipeWire.
def read_sample(text_line: str) -> dict[str, int]:
    match_result = PATTERN.fullmatch(text_line)
    if match_result is None:
        raise ValueError("malformed line of times")
    demonstration = {
        keycode: int(input_value) for keycode, input_value in match_result.groupdict().items()
    }
    if min(demonstration[name] for name in ("now", "num", "denom")) <= 0:
        raise ValueError("invalid clock or fraction")
    for data_field in ("num", "denom", "queued_buffers", "avail_buffers"):
        if demonstration[data_field] > (1 << 32) - 1:
            raise ValueError("field out of u32")
    for data_field in ("ticks", "queued", "buffered", "size"):
        if demonstration[data_field] > (1 << 64) - 1:
            raise ValueError("field out of u64")
    top = 1 << 63
    if demonstration["now"] >= top or not -top <= demonstration["delay"] < top:
        raise ValueError("field out of i64")
    return demonstration


# The clock and the ticks of a cycle, which do not go back.
def check_cycle(object_group: list[dict[str, int]]) -> None:
    for previous, current_item in itertools.pairwise(object_group):
        if current_item["now"] < previous["now"] or current_item["ticks"] < previous["ticks"]:
            raise ValueError("the clock or the ticks went back")
    if object_group[-1]["ticks"] == object_group[0]["ticks"]:
        raise ValueError("the ticks did not move on in the cycle")


def analyze_times(spoken_text: str) -> list[dict]:
    if not isinstance(spoken_text, str) or len(spoken_text.encode("utf-8")) > MAX_BYTES:
        raise ValueError("the log is over 64 KiB")
    samples = [
        read_sample(text_line)
        for text_line in spoken_text.splitlines()
        if text_line.startswith("tiempo nativo")
    ]
    anticipated = [(cycle, item_index) for cycle in (1, 2) for item_index in range(1, 6)]
    if [(m["ciclo"], m["indice"]) for m in samples] != anticipated:
        raise ValueError("samples that are missing, repeated or out of order")
    for cycle in (1, 2):
        check_cycle(samples[(cycle - 1) * 5 : cycle * 5])
    return samples


def main(argv: list[str] | None = None) -> int:
    call_arguments = sys.argv[1:] if argv is None else argv
    if len(call_arguments) != 1:
        raise SystemExit("usage: pipewire_time.py LOG")
    with Path(call_arguments[0]).open("rb") as file_item:
        spoken_text = file_item.read(MAX_BYTES + 1).decode("utf-8")
    print(json.dumps(analyze_times(spoken_text), ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
