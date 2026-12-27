#!/usr/bin/env python3
"""Compara fuente f32le mono 22050 con monitor f32le estéreo 48000."""
import argparse
import array
import math
import sys
from pathlib import Path

R0, R1 = 22050, 48000

def leer(path, canales):
    b = Path(path).read_bytes()
    if not b or len(b) % (4 * canales):
        raise ValueError(f'{path}: vacío o cuadro incompleto')
    a = array.array('f'); a.frombytes(b)
    if sys.byteorder != 'little': a.byteswap()
    if any(not math.isfinite(x) for x in a): raise ValueError(f'{path}: muestras no finitas')
    return a

def correlacion(x, y, inicio, fin, lag, paso=1):
    sx = sy = xx = yy = xy = n = 0
    for i in range(inicio, fin, paso):
        a, b = x[i], y[i + lag]
        sx += a; sy += b; xx += a*a; yy += b*b; xy += a*b; n += 1
    den = (xx - sx*sx/n)*(yy - sy*sy/n)
    return (xy-sx*sy/n)/math.sqrt(den) if den > 1e-25 else 0.0

def analizar(fuente, monitor):
    s = leer(fuente, 1); inter = leer(monitor, 2)
    y = array.array('f', inter[::2]); der = inter[1::2]
    n = (len(s)-1)*R1//R0 + 1
    if n < R1//2 or len(y) < n: raise ValueError('fuente demasiado corta o captura insuficiente')
    x = array.array('f')
    for i in range(n):
        q, r = divmod(i*R0, R1)
        x.append(s[q] if q+1 == len(s) else s[q] + (s[q+1]-s[q])*r/R1)
    # First coarse search by scattered samples; then refine to each sample.
    maxlag = len(y)-n
    salto = 24
    candidatos = [(correlacion(x,y,0,n,l,96), l) for l in range(0,maxlag+1,salto)]
    candidatos.sort(reverse=True)
    mejores = set()
    for _, c in candidatos[:8]: mejores.update(range(max(0,c-salto), min(maxlag,c+salto)+1))
    _, lag = max((correlacion(x,y,0,n,l,12), l) for l in mejores)
    corr = correlacion(x,y,0,n,lag)
    # Independent windows detect accumulated drift and internal loss.
    ventanas = 4
    resultados = []
    for k in range(ventanas):
        a, b = n*k//ventanas, n*(k+1)//ventanas
        limites = range(max(0,lag-4800), min(maxlag,lag+4800)+1, 24)
        _, c = max((correlacion(x,y,a,b,l,48), l) for l in limites)
        lo, hi = max(0,c-24), min(maxlag,c+24)
        v, loc = max((correlacion(x,y,a,b,l,4), l) for l in range(lo,hi+1))
        resultados.append((v,loc))
    drift = max(l for _,l in resultados)-min(l for _,l in resultados)
    diferencia = max(abs(a-b) for a,b in zip(y,der))
    print(f'fuente_muestras={len(s)} duracion_fuente_s={len(s)/R0:.6f} referencia_48k_muestras={n} captura_cuadros={len(y)}')
    print(f'alineacion_cuadros={lag} correlacion={corr:.6f} deriva_ventanas_ms={drift/R1*1000:.3f} diferencia_estereo_max={diferencia:.6g}')
    print('ventanas=' + ','.join(f'{v:.6f}@{l}' for v,l in resultados))
    if corr < .90 or min(v for v,_ in resultados) < .80 or drift > 480:
        raise ValueError('correlación o duración alineada fuera de tolerancia')

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('fuente'); parser.add_argument('monitor'); args = parser.parse_args()
    try: analizar(args.fuente, args.monitor)
    except (ValueError, OSError) as e:
        print(f'FALLO: {e}', file=sys.stderr); sys.exit(1)
