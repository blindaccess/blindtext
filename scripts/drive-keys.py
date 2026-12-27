#!/usr/bin/python3
"""Conduce el teclado virtual de la medición externa: manda las teclas de cada escenario por su fifo.

uso: drive-keys.py FIFO MODO [--teclas N] [--retardo-ms MS] [--intervalo-ms MS]

MODO elige la secuencia (los valores por omisión entre paréntesis):

- teclear: teclea N letras seguidas cada INTERVALO (24 y 83 ms, 12 por segundo).
- corte: espera el retardo y manda N veces Control (20, 1200 ms entre teclas), la tecla que corta la
  frase que está sonando.
- tab: espera el retardo y manda N veces Tab (12, 8000 ms entre teclas): pasa al control siguiente.
- flecha: espera el retardo y manda N veces flecha abajo (20, 5000 ms entre teclas), que pasa a la
  fila siguiente de la lista: lo que se dice de una fila termina bastante antes de la flecha siguiente.

El retardo por omisión es de 3000 ms a partir de que este guion arranca (el guion que mide lo lanza
después de abrir la ventana). Escribe cada orden en la fifo que escucha gnome-virtual-keyboard.py, que
anota la hora de cada tecla en su archivo de eventos. Termina al mandar la última tecla.
"""
from __future__ import annotations

import argparse
import sys
import time

SYMBOL_CONTROL = 0xFFE3
SYMBOL_DOWN = 0xFF54
SYMBOL_TAB = 0xFF09

SETTINGS = {
    # modo: (teclas, retardo ms, intervalo ms)
    "teclear": (24, 3000, 83),
    "corte": (20, 3000, 1200),
    "flecha": (20, 3000, 5000),
    "tab": (12, 3000, 8000),
}


def dispatch_request(fifo: str, order: str) -> None:
    with open(fifo, "w", encoding="utf-8") as file_item:
        file_item.write(order + "\n")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("fifo")
    parser.add_argument("operation_mode", choices=sorted(SETTINGS), metavar='modo')
    parser.add_argument("--teclas", type=int, dest='keycaps')
    parser.add_argument("--retardo-ms", type=int, dest='delay_ms')
    parser.add_argument("--intervalo-ms", type=int, dest='interval_ms')
    parser.add_argument("--simbolo", type=lambda spoken_text: int(spoken_text, 16), dest='symbol')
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
