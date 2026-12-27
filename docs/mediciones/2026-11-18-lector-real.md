# El lector real: estructura, hilos, arranque y latencias (f11.001 a f11.005)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek`, GNOME Shell 48.7 headless y PipeWire 1.6.11 con sumidero nulo. Datos en `2026-11-18-lector-real/`; el PCM crudo de cada corrida quedó en la VM porque ocupa decenas de megas.

## Resumen

- `blindtext` sin subcomando arranca el lector (y `blindtext lector` es el sinónimo). El núcleo que comparten el lector y el diagnóstico vive en `crates/arranque/src/lector`; en `diagnostico/hablar_foco` queda solo la salida de la medición.
- Los hilos del proceso se llaman `hilo_nucleo`, `hilo_voz`, `hilo_bus` e `hilo_entrada`, leídos de `/proc/PID/task/*/comm` con el lector corriendo.
- De `exec` a la primera muestra de «Lector activo.» en el sumidero: **44 a 67 ms** con las cachés tibias y **139,78 ms** en la primera corrida de la sesión, contra un presupuesto de 500 ms. La primera frase oída es el saludo (correlación 0,697 con la frase sintetizada); el aviso de tiempo real no se dijo en estas corridas.
- Las latencias no empeoran: foco p50 11,49 / p95 19,60 ms (n=33) y flecha p50 13,97 / p95 25,70 ms (n=24, externa), frente a 15,41 / 25,23 y 15,47 / 27,96 de las últimas mediciones comparables.
- Con SIGTERM y con SIGINT el lector cierra limpio: estado de salida 0.

## La estructura y cómo se arranca

El lazo y sus submódulos, el montaje, la voz, la entrada, los dos tiempos, la política, el reintento, la sobrecarga, la afinidad, el cuadro y el precalentado pasaron con `git mv` a `crates/arranque/src/lector`. La corrida es una sola: `lector::ejecucion::correr` monta, corre el lazo y cierra en orden. Quien la compone implementa el `Gancho`:

- `SinGancho`, el del lector real, dice «Lector activo.» al empezar y no imprime nada.
- `GanchoDiagnostico`, el de `blindtext diagnostico hablar-foco`, agrega las líneas de arranque que esperan los guiones (`aviso_tiempo_real`, `afinidad`, `listo`) y, al cerrar, el resumen con las marcas y las cuentas, el informe de audio y el desregistro.

Las marcas de latencia están siempre encendidas en el lector (cuestan unos 2 ns); el diagnóstico solo agrega imprimirlas. Las opciones de la corrida viven en `ConfiguracionLector`, con los valores por omisión de `hablar-foco`. La lógica de decisión todavía vive en `arranque::lector`; moverla a `aplicacion` quedó anotado como deuda en `docs/arquitectura.md`.

La línea de comandos del lector, por ahora, es `--afinidad`, `--porcion-us`, `--latencia`, `--adelanto`, `--eco`, `--sin-precalentado` y `--compatibilidad orca`; las opciones de prueba (`--eventos`, `--json`, `--detener-nucleo-ms`) son solo del diagnóstico. El argumento exacto `orca` queda en argv: `/proc/PID/cmdline` del proceso da `.../blindtext --compatibilidad orca`, que es lo que mira Chromium según la decisión d08.

## Los hilos

Con el lector corriendo, `/proc/PID/task/*/comm` trae:

- `hilo_nucleo`, el hilo principal, donde corre el lazo.
- `hilo_voz`, el trabajador de espeak.
- `hilo_bus`, uno por conexión del lazo de D-Bus (sesión, accesibilidad y las directas de cada aplicación).
- `hilo_entrada`, el monitor de teclado.
- `blindtext-salid` y `data-loop.0`, del cliente de PipeWire; no son del lector y no se tocan.

El hilo principal se nombra con `prctl(PR_SET_NAME)` en vez de mover el lazo a un hilo propio: moverlo rompería la herencia de afinidad y de porción que el montaje aplica sobre el hilo que llama (decisión 0056) y el despertar directo de la voz y del audio.

## Arranque hasta «Lector activo»

Método: por cada repetición, en una sesión privada, se levantan wireplumber y gnome-shell headless, se arranca el grabador del monitor del sumidero y se ejecuta `blindtext` sin subcomando con un `execv` que antes anota `CLOCK_MONOTONIC` en un archivo. El grabador deja la hora del primer cuadro con señal (`tramo ns_inicio`) y el crudo; con el crudo se correlaciona la frase «Lector activo.» sintetizada con espeak-ng es-419, como en la compuerta del hito 1. El guion es `scripts/medir-arranque-lector.sh`.

Resultados (seis repeticiones en cuatro sesiones):

- Primera corrida de una sesión recién levantada: 138,56 ms a la primera muestra y 139,78 ms al saludo.
- Repeticiones con las cachés tibias: 43,02 / 44,36; 45,04 / 46,59; 65,57 / 66,85; 65,07 / 66,55; 43,95 / 45,29 ms (primera muestra / saludo). Mediana de las seis: 56,57 ms al saludo.
- Correlación del saludo: 0,697 en todas; la plantilla del aviso de tiempo real no pasa el umbral (máximo 0,309), así que la primera frase oída en estas corridas es el saludo, no el aviso.
- El presupuesto de 500 ms de `docs/arquitectura.md` se cumple con margen: 3,6 veces en la corrida más lenta y 7,5 a 11 veces en las tibias.

La comparación con el aviso: en las corridas de diagnóstico de esta misma VM el callback de audio informó `politica=other` y el aviso de tiempo real sí se dijo (está en el interno de la serie de flecha). Cuando el aviso se dice, el saludo espera detrás de él, porque el aviso es hablado por diseño y va primero. La cifra de arriba es la del saludo como primera frase, que es el caso con tiempo real.

## Latencias de foco y de flecha

Series cortas, con los guiones de siempre y el binario release:

- **Foco** (`scripts/pruebas-hablar-foco.sh --eventos 20`, n=33 completas de 35): evento de foco a primer cuadro audible, p50 11,49 ms, p95 19,60 ms, p99 20,76 ms. Por tramo: evento a foco resuelto 13,36 µs, foco resuelto a orden a voz 1,85 µs, orden a primer pcm 145,84 µs, primer pcm a cuadro entregado 11,04 ms, entregado a audible 4,40 ms. Sin cortes de audio ni descartes por sobrecarga. Los tramos propios coinciden con `2026-11-17-presentacion-sin-reservas.md` (13,28 µs, 1,6 µs, 144,7 µs, 10,73 ms), así que el cambio de módulos no agregó nada al camino. La última serie de foco publicada (`2026-11-18-precalentado-ventana.md`, 120 eventos, escenario de ventanas) dio p50 15,41 y p95 25,23; esta queda por debajo.
- **Flecha** (dos series de 12 flechas con `scripts/medir-externo-foco.sh`, n=24): por correlación desde el sumidero, p50 13,97 ms y p95 25,70 ms; descontada la calibración de la vía de observación (2,43 ms), 11,54 y 23,27 ms; con las marcas internas de blindtext, p50 11,45 y p95 23,12. La validación externa contra las marcas internas da 2,41 ms de desfase de mediana, el sesgo ya documentado en la compuerta del hito 1. La última medición comparable (`2026-11-18-hito1-externo.md`, n=36) dio p50 15,47 y p95 27,96: ninguna de las dos series cortas empeora esas cifras.
- **`medir-hito1.sh` completo** (seis series alternadas de orca y blindtext, 12 flechas cada una, `--series 1`): corrió de punta a punta y su análisis dio para blindtext p50 10,91 y p95 25,33 ms (n=12), otra vez por debajo de la medición anterior. Orca quedó en 32,88 / 46,39 en esa corrida.
- **Cierre con señal**: con `kill -TERM` y con `kill -INT` el proceso sale con estado 0, después de desregistrar los eventos del bus y soltar la voz y el audio en orden.

## Qué no muestra

- La medición de arranque es de la VM y de una sola aplicación GTK4 en los escenarios de latencia; no se probaron otras aplicaciones ni un escritorio real.
- El saludo se midió con el aviso de tiempo real apagado (primera frase = saludo). Cuando el aviso se dice, el saludo arranca después del aviso; eso no se midió en audio.
- `--compatibilidad orca` se comprobó en argv; no se corrió Chromium para ver su detección.
- Las series de latencia son cortas (33 y 24 eventos) y con una sola corrida de foco; el p50 de flecha varía entre 12,58 y 17,30 ms según la serie.
- Dos intentos de la serie de flecha fallaron con «mutter no creó la sesión de RemoteDesktop» y el reintento anduvo; no se investigó la causa. El primero de esos intentos dejó procesos privados que se terminaron a mano.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM `cargo build --release -p arranque --bin blindtext` con `flock ~/verificar.cerrojo` y `nice -n 19`.
2. Arranque e hilos: `flock ~/verificar.cerrojo scripts/medir-arranque-lector.sh --salida PREFIJO --repeticiones 3` (y con `--senal INT` para el cierre por SIGINT). Imprime `primera_muestra_ms`, `saludo_ms` y los hilos; deja `PREFIJO-N.estado` con el estado de salida.
3. Foco: `flock ~/verificar.cerrojo scripts/pruebas-hablar-foco.sh --eventos 20 --binario target/release/blindtext --salida PREFIJO.txt` y `target/release/blindtext diagnostico latencia PREFIJO.txt`.
4. Flecha: `flock ~/verificar.cerrojo scripts/medir-externo-foco.sh --sujeto blindtext --escenario flecha --eventos 12 --binario target/release/blindtext --salida PREFIJO` y `python3 scripts/analizar-medicion-externa.py --escenario flecha --correlacion blindtext=es-419 --interno-blindtext blindtext "blindtext=PREFIJO"`.
5. Hito 1 corto: `flock ~/verificar.cerrojo scripts/medir-hito1.sh DIR --series 1 --escenarios flecha --binario target/release/blindtext`.
