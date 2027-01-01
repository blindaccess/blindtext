#!/usr/bin/python3
"""Drives the virtual keyboard of the external measurement: sends the keys of each scenario through
its fifo.

usage: drive-keys.py FIFO MODE [--teclas N] [--retardo-ms MS] [--intervalo-ms MS]

MODE chooses the sequence (the defaults are between parentheses):

- teclear: types N letters in a row, one each interval (24 and 83 ms, 12 a second).
- corte: waits and sends Control N times (20, 1200 ms between keys), the key that cuts the phrase
  that is sounding.
- tab: waits and sends Tab N times (12, 8000 ms between keys): it goes to the next control.
- flecha: waits and sends the down arrow N times (20, 5000 ms between keys), which goes to the next
  row of the list: what is said of a row ends well before the next arrow.

The wait is 3000 ms by default since this script starts (the script that measures runs it after the
window opens). It writes each order in the fifo that gnome-virtual-keyboard.py listens to, which
notes the time of each key in its file of events. It ends when the last key is sent.
"""

from __future__ import annotations

import argparse
import sys
import time

from fifo_orders import send_order

SYMBOL_CONTROL = 0xFFE3
SYMBOL_DOWN = 0xFF54
SYMBOL_TAB = 0xFF09

SETTINGS = {
    # mode: (keys, wait ms, interval ms)
    "teclear": (24, 3000, 83),
    "corte": (20, 3000, 1200),
    "flecha": (20, 3000, 5000),
    "tab": (12, 3000, 8000),
}


def dispatch_request(fifo: str, order: str) -> None:
    send_order(fifo, order)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("fifo")
    parser.add_argument("operation_mode", choices=sorted(SETTINGS), metavar="mode")
    parser.add_argument("--teclas", type=int, dest="keycaps")
    parser.add_argument("--retardo-ms", type=int, dest="delay_ms")
    parser.add_argument("--intervalo-ms", type=int, dest="interval_ms")
    parser.add_argument("--simbolo", type=lambda spoken_text: int(spoken_text, 16), dest="symbol")
    args = parser.parse_args()
    keycaps, processing_delay, interval = SETTINGS[args.operation_mode]
    if args.keycaps is not None:
        keycaps = args.keycaps
    if args.delay_ms is not None:
        processing_delay = args.delay_ms
    if args.interval_ms is not None:
        interval = args.interval_ms
    time.sleep(processing_delay / 1000)
    if args.operation_mode == "teclear":
        dispatch_request(args.fifo, f"teclear {keycaps} {interval}")
        print(f"listo: teclear {keycaps} cada {interval} ms", flush=True)
        return 0
    symbol = {"corte": SYMBOL_CONTROL, "tab": SYMBOL_TAB}.get(args.operation_mode, SYMBOL_DOWN)
    if args.symbol is not None:
        symbol = args.symbol
    for _ in range(keycaps):
        dispatch_request(args.fifo, f"tecla {symbol:x}")
        print(f"tecla {symbol:x}", flush=True)
        time.sleep(interval / 1000)
    return 0


if __name__ == "__main__":
    sys.exit(main())
