"""Repeat one key of a latency scenario at the pace of the reader and time each answer."""

import os
from importlib import import_module
from pathlib import Path
import re
import sys
import time

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")

END = 0xFF57
QUIET_NS = 300_000_000
LIST_STEPS = 39
ANSWER_NS = 8_000_000_000
IDLE_NS = int(os.environ.get("REPEAT_IDLE_S", "10")) * 1_000_000_000


class Follower:
    """Read the complete lines that another process adds to a file."""

    def __init__(self, path, pattern):
        self.path, self.pattern, self.offset, self.found = path, re.compile(pattern), 0, []

    # Keep the numbers of each new matching line.
    def update(self):
        with open(self.path, encoding="utf-8") as source:
            source.seek(self.offset)
            text = source.read()
        complete = text[: text.rfind("\n") + 1]
        self.offset += len(complete.encode())
        self.found += [tuple(map(int, match)) for match in self.pattern.findall(complete)]
        return self.found


# Prepare the screen where the key will be repeated.
def prepare(fifo, scenario):
    driver.wait_until_ready({"chromium": 42000, "editor": 18000, "firefox": 18000}.get(scenario, 5000))
    if scenario == "firefox":
        driver.combination(fifo, 0xFFE9, ord("f"))
    elif scenario == "chromium":
        driver.with_reader(fifo, ord(" "))
    elif scenario == "terminal":
        driver.with_reader(fifo, ord("r"))
    elif scenario == "editor":
        driver.transmit_message(fifo, "tecla FF1B")
        driver.wait_until_ready(400)
        driver.combination(fifo, driver.CONTROL, ord("1"))
        driver.wait_until_ready(400)
        driver.combination(fifo, driver.CONTROL, driver.START)
    driver.wait_until_ready(8000)


# Wait until the monitor has been silent for the requested time.
def wait_quiet(spans, quiet_ns, since):
    deadline = time.monotonic_ns() + quiet_ns + ANSWER_NS
    while time.monotonic_ns() < deadline:
        last = max([since] + [end for _, end in spans.update()[-4:]])
        if time.monotonic_ns() - last >= quiet_ns:
            return
        time.sleep(0.01)
    raise TimeoutError("the monitor never became quiet")


# Return when the key was sent and when its answer began.
def time_key(fifo, scenario, keys, spans, symbol):
    before, known = len(keys.update()), len(spans.update())
    if scenario == "terminal":
        driver.with_reader(fifo, symbol)
    else:
        driver.transmit_message(fifo, f"tecla {symbol:X}")
    deadline, pressed = time.monotonic_ns() + ANSWER_NS, None
    while time.monotonic_ns() < deadline:
        time.sleep(0.01)
        pressed = pressed or next((ns for ns, key in keys.update()[before:] if key == symbol), None)
        start = next((begin for begin, _ in spans.update()[known:] if pressed and begin > pressed), None)
        if start:
            return pressed, start
    return pressed, None


# Repeat the key, cutting each answer after its first sound.
def steps(fifo, output, _interval_ms):
    scenario, count = os.environ["REPEAT_SCENARIO"], int(os.environ["REPEAT_COUNT"])
    symbol = {"terminal": END, "window": driver.RETURN, "table": driver.RETURN,
              "idle": driver.TABULATOR}.get(scenario, driver.DOWN)
    prefix = Path(output)
    keys = Follower(prefix.with_suffix(".teclas"), r"(?m)^tecla .*?ns=(\d+).*?simbolo=(\d+)")
    spans = Follower(prefix.with_suffix(".tramos"), r"(?m)^tramo ns_inicio=(\d+) ns_fin=(\d+)")
    prepare(fifo, scenario)
    two_steps = scenario in ("window", "table")
    with prefix.with_suffix(".csv").open("w", encoding="utf-8", buffering=1) as table:
        print("sample,kind,key_ns,audio_ns", file=table)
        wait_quiet(spans, QUIET_NS, time.monotonic_ns())
        for index in range(count * (2 if two_steps else 1)):
            if scenario == "idle":
                wait_quiet(spans, IDLE_NS, spans.update()[-1][1])
            if scenario == "list":
                symbol = driver.UP if index // LIST_STEPS % 2 else driver.DOWN
            pressed, start = time_key(fifo, scenario, keys, spans, symbol)
            print(f"{index},{'back' if two_steps and index % 2 else 'answer'},{pressed},{start or ''}", file=table)
            time.sleep(0.12)
            driver.transmit_message(fifo, f"tecla {driver.CONTROL:X}")
            wait_quiet(spans, QUIET_NS, time.monotonic_ns())
    if scenario == "firefox":
        driver.transmit_message(fifo, "tecla FF1B")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1500)


driver.steps = steps
raise SystemExit(driver.main())
