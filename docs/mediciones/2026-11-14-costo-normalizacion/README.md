# Costo de normalización: comparación y filtro conservador

Este registro conserva dos comparaciones de costo de normalización en Linux x86_64, en la VM `blindtext-pruebas`, con Rust 1.99.1 y perfil `medicion`. Las dos tandas usaron el mismo fixture, configuración de entrada, opciones y salidas; la procedencia registra la comprobación de igualdad. Los CSV y JSON originales, los hashes y metadatos están en `inicial/` y `filtro/`.

## Comparación inicial: v1.01.83 y v1.01.84

Se ejecutaron cuatro procesos por revisión en orden ABBA/BAAB: v1.01.83, v1.01.84, v1.01.84, v1.01.83; luego v1.01.84, v1.01.83, v1.01.83, v1.01.84. Cada proceso aporta 1000 muestras calientes por cada uno de los tres casos: simple, formatos e identificadores. Eso da cuatro réplicas de proceso y 4000 muestras por caso y revisión.

Rangos entre los cuatro procesos, en nanosegundos, expresados como p50 / p95 / p99:

- Simple: v1.01.83, 1244–1268 / 1252–1288 / 1272–1376; v1.01.84, 2219–2238 / 2245–2269 / 2408–2575.
- Formatos: v1.01.83, 1783–1811 / 1812–1857 / 1861–1970; v1.01.84, 2771–2816 / 2798–2860 / 2948–3128.
- Identificadores: v1.01.83, 1829–1850 / 1854–1883 / 1914–1984; v1.01.84, 2789–2831 / 2824–2885 / 2987–3205.

Los tres casos medidos —simple, formatos e identificadores— no incluyen emoji. En ellos, las medianas de v1.01.84 son aproximadamente un microsegundo mayores. La comparación entre tags no aísla una causa: además de diferencias en el código, hay diferencias de versiones y paquetes entre las revisiones.

## Comparación del filtro conservador

Se comparó v1.01.84 con el candidato `469d5070e2a8bf5518d276cce5a76d7fdeaf3f7c`, en orden ABBA/BAAB: v1.01.84, candidato, candidato, v1.01.84; luego candidato, v1.01.84, v1.01.84, candidato. Hay cuatro procesos por variante y 1000 muestras calientes por caso y proceso. La procedencia marca la tanda como aprobada y confirma salidas iguales.

Rangos entre los cuatro procesos, en nanosegundos, p50 / p95 / p99:

- Simple: v1.01.84, 2218–2230 / 2240–2256 / 2423–2482; candidato, 1270–1296 / 1289–1316 / 1341–1387.
- Formatos: v1.01.84, 2785–2847 / 2817–2886 / 2999–3089; candidato, 1864–1889 / 1889–1944 / 1969–1985.
- Identificadores: v1.01.84, 2799–2810 / 2838–2850 / 2988–3085; candidato, 1816–1849 / 1836–1888 / 1952–1967.

El candidato reduce el costo medido en los tres casos; ninguno incluye emoji. Según la procedencia, `469d507` contiene el filtro conservador y sus pruebas sobre v1.01.84, con los documentos de cierre excluidos. La comparación muestra recuperación de la mayor parte del aumento observado para estas entradas. No mide el costo aislado de emoji ni permite atribuirle la regresión o la recuperación.

## Alcance y lectura

Cada proceso ejecuta 100 rondas de calentamiento, que no se registran en el CSV; luego aporta 1000 mediciones calientes por caso, 1000 intervalos vacíos de control y la primera invocación real del proceso para el caso simple. Esa primera invocación se reporta aparte: incluye el estado inicial del proceso y no se mezcla con las muestras calientes. El control sirve para observar el costo del intervalo de reloj; los analizadores indican que no se resta. Los dos procesos que aparecen juntos en cada JSON se resumen por separado; no se agrupan ni se hace una inferencia de significación estadística.

La medición comprende normalización y copia al writer del fixture. No incluye cola, voz ni audio, y no es latencia del lector. Los resultados se limitan a estas entradas, opciones, VM y perfil. No se extrapolan a oraciones arbitrarias ni se atribuyen exclusivamente a emoji.

La procedencia registra Linux x86_64, Rust 1.99.1, perfil `medicion`, `nice 19`, dos jobs de compilación e incremental desactivado. La compilación ocurrió antes de ejecutar los binarios y no durante las mediciones. Los CSV y JSON están en sus subcarpetas; `ejecutar.py` y `fuentes.json` preservan la orquestación y los identificadores de fuentes usados. El script de orquestación requiere los archivos de fuentes archivadas y un directorio de destino vacío; esos tarballs, los binarios y los logs de compilación no se incluyen aquí.

Esta evidencia documenta las dos tandas y no se cuenta como un nuevo punto del plan.
