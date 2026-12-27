#!/usr/bin/env python3
"""Audita PCM crudo intercalado f32le estéreo, capturado a 48 kHz."""
import argparse
import math
import struct
import sys

p = argparse.ArgumentParser()
p.add_argument('archivo')
p.add_argument('--tasa', type=int, default=48000, help='tasa de captura verificada por separado')
p.add_argument('--tono', action='store_true', help='control de 1 kHz y 3 s')
a = p.parse_args()
if a.tasa <= 0:
    sys.exit('tasa inválida')
b = open(a.archivo, 'rb').read()
if not b or len(b) % 8:
    sys.exit('PCM vacío o cuadro incompleto')
frames = list(struct.iter_unpack('<ff', b))
if any(not math.isfinite(x) for f in frames for x in f):
    sys.exit('PCM contiene valores no finitos')
mono = [(l + r) / 2 for l, r in frames]
peak = max(abs(x) for x in mono)
threshold = max(peak * 0.03, 0.0001)
active = [i for i, x in enumerate(mono) if abs(x) > threshold]
if not active:
    sys.exit('sin señal por encima del umbral')
first, last = active[0], active[-1]
longest = max((j-i-1 for i, j in zip(active, active[1:])), default=0)
duration = (last - first + 1) / a.tasa
center = mono[first + (last-first)//4:first + 3*(last-first)//4]
crossings = sum(1 for x, y in zip(center, center[1:]) if x <= 0 < y)
freq = crossings * a.tasa / max(1, len(center)-1)
diff = max(abs(l-r) for l, r in frames)
print(f'cuadros_captura={len(frames)} pico={peak:.6f} diferencia_canales_max={diff:.6f}')
print(f'primer_cuadro={first} ultimo_cuadro={last} duracion_s={duration:.6f} hueco_bajo_umbral_ms={1000*longest/a.tasa:.3f} cruces_positivos_hz={freq:.3f}')
if a.tono and (abs(freq-1000) > 5 or abs(duration-3) > 0.05 or longest/a.tasa > 0.01):
    sys.exit('FALLA: tono fuera de tolerancia; revisar captura, reloj y subcorridas')
if a.tono:
    print('tono: pasa tolerancias del control; no acredita continuidad de Daniela')
else:
    print('voz: la duración entre extremos incluye pausas; no determina continuidad por sí sola')
