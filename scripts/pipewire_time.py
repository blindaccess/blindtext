"""Parser de muestras temporales de callback PipeWire."""
import json
import re
import sys

MAX_BYTES = 64 * 1024
PATTERN = re.compile(
    r"tiempo nativo ciclo (?P<ciclo>[12]) indice (?P<indice>[1-5]) "
    r"now (?P<now>\d+) num (?P<num>\d+) denom (?P<denom>\d+) "
    r"ticks (?P<ticks>\d+) delay (?P<delay>-?\d+) queued (?P<queued>\d+) "
    r"buffered (?P<buffered>\d+) queued_buffers (?P<queued_buffers>\d+) "
    r"avail_buffers (?P<avail_buffers>\d+) size (?P<size>\d+)"
)
def analyze_times(spoken_text: str) -> list[dict]:
    if not isinstance(spoken_text, str) or len(spoken_text.encode("utf-8")) > MAX_BYTES:
        raise ValueError("log excede 64 KiB")
    samples = []
    for text_line in spoken_text.splitlines():
        if not text_line.startswith("tiempo nativo"):
            continue
        match_result = PATTERN.fullmatch(text_line)
        if match_result is None:
            raise ValueError("línea temporal malformada")
        demonstration = {keycode: int(input_value) for keycode, input_value in match_result.groupdict().items()}
        if demonstration["now"] <= 0 or demonstration["num"] <= 0 or demonstration["denom"] <= 0:
            raise ValueError("reloj o fracción inválidos")
        for data_field in ("num", "denom", "queued_buffers", "avail_buffers"):
            if demonstration[data_field] > (1 << 32) - 1:
                raise ValueError("campo fuera de u32")
        for data_field in ("ticks", "queued", "buffered", "size"):
            if demonstration[data_field] > (1 << 64) - 1:
                raise ValueError("campo fuera de u64")
        if demonstration["now"] > (1 << 63) - 1 or not -(1 << 63) <= demonstration["delay"] < (1 << 63):
            raise ValueError("campo fuera de i64")
        samples.append(demonstration)
    anticipated = [(cycle, item_index) for cycle in (1, 2) for item_index in range(1, 6)]
    if [(m["ciclo"], m["indice"]) for m in samples] != anticipated:
        raise ValueError("muestras ausentes, duplicadas o fuera de orden")
    for cycle in (1, 2):
        object_group = samples[(cycle - 1) * 5 : cycle * 5]
        for previous, current_item in zip(object_group, object_group[1:]):
            if current_item["now"] < previous["now"] or current_item["ticks"] < previous["ticks"]:
                raise ValueError("reloj o ticks regresivos")
        if object_group[-1]["ticks"] == object_group[0]["ticks"]:
            raise ValueError("ticks sin avance en el ciclo")
    return samples


def main(argv=None) -> int:
    call_arguments = sys.argv[1:] if argv is None else argv
    if len(call_arguments) != 1:
        raise SystemExit("uso: pipewire_time.py LOG")
    with open(call_arguments[0], "rb") as file_item:
        spoken_text = file_item.read(MAX_BYTES + 1).decode("utf-8")
    print(json.dumps(analyze_times(spoken_text), ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
