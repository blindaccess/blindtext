# El hito 1 medido desde el audio externo: flecha, eco a 12 por segundo y corte (f11.033)

Fecha: 2026-11-18. Cierra lo que quedó abierto en `2026-11-17-hito1-orca.md`: la flecha de blindtext se medía con sus marcas internas porque su fila nueva arranca pegada al corte de la anterior, y el eco se medía a 1,5 por segundo porque a 12 el eco nuevo no dejaba silencio. Ahora las dos cosas se miden en el audio del sumidero, con la misma herramienta para los dos lectores. VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con GNOME Shell 48.7 headless, PipeWire 1.6.11 con sumidero nulo, Orca 51.1 con speech-dispatcher 0.12.0 y espeak-ng 1.52.0, y blindtext release de la rama `deepseek` (1.02.09 con f06.035). Datos, análisis y compuerta en `2026-11-18-hito1-externo/`.

## Resumen

Misma herramienta para los dos lectores en los tres escenarios: la hora monotónica de la tecla del teclado virtual de Mutter y el audio del monitor del sumidero. Cifras crudas, en milisegundos, con 3 series de cada lector por escenario:

- Corte (tecla que interrumpe una frase larga, de la tecla a la última muestra de la voz vieja): blindtext p50 16,56 y p95 27,86 (n=55); Orca p50 22,04 y p95 31,62 (n=53). Gana blindtext.
- Eco de carácter a 12 por segundo, el ritmo del escenario (tecla a primer cuadro del eco nuevo, por correlación): blindtext p50 13,90 y p95 25,65 (n=72); Orca p50 24,41 y p95 29,02 (n=52 de 72 teclas). Gana blindtext.
- Flecha en lista (flecha abajo a primer cuadro de la fila nueva): blindtext p50 15,47 y p95 27,96 (n=36, por correlación desde el sumidero); Orca p50 27,62 y p95 258,48 (n=36, por tramos). Gana blindtext.
- La compuerta del hito 1 pasa con estas cifras. La flecha de blindtext ya no depende de sus marcas internas.

## El diagnóstico de la fila pegada al corte

La fila nueva de blindtext no dejaba silencio antes de arrancar. La causa no es un defecto de la voz: la presentación de una fila ocupa casi todo el intervalo de 5 s entre flechas.

- El primer tiempo dice "Elemento N de la lista de prueba, elemento de lista": 3424 ms sintetizados, de los cuales 3123 ms tienen señal y 301 ms son el silencio final que agrega espeak.
- Después, ya encolada, la continuación dice la posición, por ejemplo "dos de cuarenta": unos 1300 ms, también con sus 301 ms de cola.
- En la corrida de diagnóstico la voz de la fila anterior terminaba unos 20 ms antes de la flecha siguiente. La flecha corta esa cola y la frase nueva arranca pegada, así que no hay ningún silencio de 1 ms: por eso el método de tramos no podía ver el arranque de la fila nueva.

No se corrigió nada: la voz está completa y en orden. Queda anotado como mejora posible que el lazo copia también el silencio final de cada síntesis (solo recorta el inicial), lo que retrasa unos 300 ms el arranque de la continuación encolada; cambiarlo toca el camino de audio y necesita su propia medición.

## El método: correlación con la frase sintetizada

`scripts/correlacion.py` sintetiza con espeak-ng el texto que el lector debería decir y lo busca en el PCM crudo que deja `grabador-sumidero.py --crudo` (estéreo f32 a 48 kHz, con la hora monotónica de su primer cuadro en `PCM.inicio`), por correlación cruzada normalizada.

- Eco: la letra tecleada, que queda anotada en `PREFIJO.teclas` (si el compositor pierde una, no se corre la cuenta).
- Flecha: la fila nueva, "Elemento N+1 de la lista de prueba, elemento de lista".
- Voz: es-419 para blindtext; para Orca, la voz `en` de espeak-ng, que es la que usa speech-dispatcher en esta configuración.
- Plantillas: 45 ms para el eco a 12 por segundo, donde la letra anterior se corta a los 83 ms; 200 ms para el eco a 1,5 por segundo, donde la letra suena entera; 400 ms para la flecha de blindtext y 200 ms para la de Orca.
- La búsqueda de cada eco termina antes de la tecla siguiente (el 90 % del intervalo, 75 ms a 12 por segundo y 300 ms a 1,5) para no confundir la letra con la de después. La flecha busca 1,6 s.
- El arranque es la mejor alineación (el máximo de la correlación) cuando pasa el umbral 0,4, igual para los dos lectores.

Se probó primero la regla de "primera posición por encima del umbral", como estaba propuesta, y no sirve: contra las marcas internas de blindtext la diferencia queda en −6,18 ms de mediana en la flecha y −7,54 ms en el eco; el cruce del umbral se adelanta al mejor ajuste. La mejor alineación, en cambio, da +2,48 ms en la flecha y +2,16 ms en el eco, estable. La regla quedó descartada, aunque con ella las cifras de blindtext se vieran mejores.

## Validación

Contra las marcas internas de blindtext (externa menos interna, en milisegundos):

- Flecha: n=36, p50 2,48, p95 3,05, entre 1,87 y 3,12. Es la calibración de la vía de observación para esta medición y es estable.
- Eco a 12 por segundo: n=72, p50 2,16, p95 3,14; dos casos de 72 se van a +12,71 y −16,91 porque la letra cortada deja milisegundos de ambigüedad con la anterior.
- Eco a 1,5 por segundo, medido por correlación con plantilla de 200 ms: n=71, p50 2,93, p95 8,93, un caso de −13,38.
- Corte: sigue por tramos; la diferencia es 7,72 ms (p95 8,22), la misma de la medición anterior (7,7 ms).

La calibración de 21,35 ms del documento de foco pertenecía al método de bloques; la vía de correlación está unos 2,5 ms después de la marca interna.

Los casos sintéticos de `scripts/pruebas-correlacion.py` (sin escritorio ni audio, 5 de 5) comprueban que la correlación devuelve la posición exacta de una copia, que no depende del volumen ni del nivel medio, que no encuentra un patrón ausente, que encuentra el arranque cuando la señal anterior no deja silencio (a media milésima del lugar exacto) y que una plantilla más larga que la ventana no inventa una posición.

Para Orca no hay marcas internas; se validó contra su método de tramos, que sí ve el arranque cuando deja silencio:

- Eco a 1,5 por segundo: correlación 30,73 / 77,67 contra tramos 29,15 / 76,60 (p50 / p95). Coinciden dentro de 1,6 ms.
- Flecha: la correlación da 40,21 de mediana contra 27,62 de los tramos, y un caso se va a 1,48 s (una frase repetida más adelante en la ventana). La voz de speech-dispatcher no se pudo igualar lo suficiente, así que la flecha de Orca se sigue midiendo por tramos, como preveía la tarea.

## Resultados por escenario

- Corte: blindtext 16,56 / 27,86 (n=55; 4 teclas descartadas sin voz y 1 sin silencio); Orca 22,04 / 31,62 (n=53; 7 descartadas). Series de blindtext 16,25 / 27,51; 17,49 / 27,86; 16,13 / 28,18. Series de Orca 19,58 / 28,19; 22,52 / 32,30; 21,46 / 31,86.
- Eco a 12 por segundo: blindtext 13,90 / 25,65 (n=72, ninguna tecla perdida); Orca 24,41 / 29,02 (n=52; 20 teclas por debajo del umbral o fuera de la ventana de 75 ms). Series de blindtext 13,90 / 27,54; 12,76 / 24,48; 14,10 / 25,06.
- Eco a 1,5 por segundo, de comparación y por tramos para los dos: blindtext 12,91 / 21,86 (n=72); Orca 29,15 / 76,60 (n=72).
- Flecha: blindtext 15,47 / 27,96 (n=36; series 16,12 / 27,28; 13,93 / 28,10; 14,89 / 24,11); Orca 27,62 / 258,48 (n=36). Dos flechas de 36 (una en la serie 1 y otra en la 3) tardaron 260,00 y 258,48 ms; sin ellas el p95 de Orca sería 37,76, como en la medición anterior, que tuvo un solo caso de 259,85. Las dos quedan en las cifras.

## Compuerta del hito 1

`scripts/compuerta-hito1.py --directorio docs/mediciones/2026-11-18-hito1-externo/compuerta` compara, por escenario, el p50 y el p95 de cada lector y exige que blindtext gane los dos. Salida en `compuerta.txt`; `compuerta/eco.json` es el eco a 12 por segundo, el ritmo real del escenario (`eco12.json`), y `eco15.json` queda como comparación.

- corte: gana blindtext en p50 y p95.
- eco: gana blindtext en p50 y p95.
- flecha: gana blindtext en p50 y p95.
- Compuerta: **pasa**. No se suma a `verificar.sh`: son mediciones largas que necesitan escritorio.

## Qué queda sin medir

- El eco a 12 por segundo de Orca solo se pudo correlacionar en 52 de 72 teclas; las otras 20 quedaron por debajo del umbral o más allá de la ventana. Si esas teclas fueran más lentas, el p95 de Orca subiría, no bajaría.
- La correlación de Orca no reproduce su voz para la flecha (sesgo de +12 ms de mediana y un falso positivo a 1,48 s), así que Orca sigue midiéndose por tramos. En eco, la correlación de Orca solo está validada a 1,5 por segundo contra tramos.
- A 12 por segundo la letra se corta a los 83 ms: la correlación tiene dos casos de 72 con ±13 ms de ambigüedad en blindtext, así que la cifra por letra no es exacta aunque la distribución agregada coincida con las marcas internas.
- El silencio final de cada síntesis no se recorta y retrasa la continuación encolada unos 300 ms; no se cambió el camino de audio.
- Sonido real: todo es el sumidero nulo, sin dispositivo ni conversor. Aplicaciones que no sean la GTK4 de prueba no se probaron en estos escenarios. Orca con la salida `pulse` sigue pendiente.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM compilar `cargo build --release -p arranque --bin blindtext` con `flock ~/verificar.cerrojo`, `nice -n 19` y `CARGO_BUILD_JOBS=2`.
2. `flock ~/verificar.cerrojo scripts/medir-hito1.sh DIRECTORIO --series 3 --binario RUTA/blindtext`: corre corte, eco12, eco15 y flecha, con las series alternadas orca blindtext blindtext orca orca blindtext, y deja `DIRECTORIO/analisis-ESCENARIO.txt` y `DIRECTORIO/ESCENARIO.json`.
3. `scripts/pruebas-correlacion.py` (necesita numpy) y `scripts/compuerta-hito1.py --directorio DIRECTORIO`.
