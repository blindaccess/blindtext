# Primer PCM de Daniela tras el reposo

Se midió la revisión `78ba5b11` en Debian 13, VM 201,
con ONNX Runtime 1.31.1. La sonda conserva las sesiones
calientes y reutiliza las áreas de memoria. Usa dos hilos,
las escalas de ruido en cero, la frase media de `banco_piper`
y el perfil `2,10,16,128,16` de lectura larga. Mide desde el
fin de la espera hasta el primer PCM en memoria.

Ocho bloques balanceados alternan 0, 1, 10 y 60 segundos.
Cada intervalo aparece dos veces en cada posición. Las
32 órdenes produjeron 28.672 muestras a 22.050 Hz.

| Reposo | Mínimo | Mediana | Máximo | Mediana de la diferencia por bloque frente a 0 s | CPU acumulada durante las ocho esperas |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 s | 93,035 ms | 93,669 ms | 97,390 ms | 0 ms | 0 s |
| 1 s | 95,012 ms | 95,464 ms | 95,884 ms | +1,536 ms | 4,17 s |
| 10 s | 92,527 ms | 95,939 ms | 97,120 ms | −0,296 ms | 4,19 s |
| 60 s | 95,185 ms | 95,582 ms | 95,985 ms | +1,812 ms | 4,17 s |

El tiempo acumulado de CPU corresponde a `utime + stime`
del proceso de prueba y sus hilos durante la espera, a
100 ticks por segundo. Incluye el trabajo que persista
tras la orden anterior. La VM no expone contadores de
energía. Con ocho observaciones por intervalo queda por
medir el percentil 99. f12.044 sigue parcial y el lector
continúa sin latido de calentamiento.

Para repetir, ubicar `repetir.sh` en el directorio privado
que contiene `repo/`, con la revisión indicada y los
modelos y ORT en las rutas del guion. Aplicar `sonda.patch`
desde `repo/` con `git apply --unidiff-zero`. En VM 201, lanzar desde el
directorio privado con
`flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 bash repetir.sh`.
El guion limpia su target y conserva el CSV y el entorno.

Resultados · Entorno · SHA-256 de las entradas.
