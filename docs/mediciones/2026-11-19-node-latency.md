# node.latency: cuánto grafo se obtiene y cuánto aguanta (f09.037)

Fecha: 2026-11-19 (corridas del 17 al 18). Decisión: `docs/decisiones/0057-node-latency-por-omision.md`. Datos crudos en `docs/mediciones/2026-11-19-node-latency/` (`corta/` con las marcas completas; `carga/` solo con los resúmenes de cierre, sin las líneas `marca`, `dicho` y `despertar_bus`).

## Criterio, escrito antes de medir

El valor por omisión de `node.latency` es la cifra más baja que no produce ningún corte en diez minutos con focos seguidos bajo carga. Corte quiere decir subcorrida o callback tardío (`audio_cortes` del informe de `hablar-foco`; tardío es un intervalo entre callbacks mayor que una vez y media el período del ciclo). Cero en los dos. Antes de gastar diez minutos, un valor tenía que pasar una corrida corta de 60 focos.

## Método

- VM 201 (Debian 13, 4 vCPU compartidas, 3 GiB), GNOME 48.7 headless, PipeWire 1.6.11 privado con sumidero nulo (`scripts/audio-nulo.sh`), eSpeak NG, binario `release`. Todo dentro de `flock ~/verificar.cerrojo nice -n 19`, con otros trabajos usando la VM entre corridas.
- El PipeWire de la VM fija `default.clock.min-quantum = 1024` (regla `cpu.vm.name`). Para poder pedir menos, `scripts/pruebas-hablar-foco.sh` tiene ahora `--min-quantum N` (o `BLINDTEXT_MIN_QUANTUM`): copia la configuración del prefijo de PipeWire a una carpeta temporal, cambia ese valor y la borra al terminar. No se toca ni la configuración del sistema ni la del prefijo. Todas las series usan `min-quantum` 32, salvo una de control con 1024.
- Cada valor se pidió como `cuadros/48000` (`--latencia N --latencia-base 48000`), así los cuadros son los del grafo. Las series de diez minutos de 256 con cuatro bucles y sin carga usan el binario con el valor por omisión nuevo (la primera, sin opciones) o la opción explícita (el resto).
- Corrida corta: 60 focos (`scripts/medir-series-hablar-foco.sh`, análisis con `scripts/analizar-series-hablar-foco.py`, que ahora también junta `audio_cortes`). Tres corridas para 32, 64, 128 y 256, una para 1024 y una de control con `min-quantum` 1024 y pedido 128.
- Corrida larga: unos 1200 focos en 610 s con la aplicación GTK moviendo el foco cada medio segundo. No hay `stress-ng` en la VM: la carga son bucles de CPU (`sh -c 'while :; do :; done'`), todos con la misma prioridad que el lector (`nice` 19 heredado del cerrojo), sin tiempo real (la VM no lo permite, `RLIMIT_RTPRIO` 0). Cuatro bucles (uno por vCPU), dos bucles y ninguno.

## Cuánto efectivo y demora informada

`pw_stream_get_time` (línea `cuanto_efectivo`), cuadros del flujo a 22,05 kHz; el ciclo se confirma con el mínimo y el máximo que ve el callback.

- Pedido 32: `size` 15, ciclo de 14 a 42. Pedido 64: `size` 29 o 30, ciclo de 29 a 57. Pedido 128: `size` 58 o 59, ciclo de 58 a 86. Pedido 256: `size` 118, ciclo de 117 a 145. Pedido 1024: `size` 470, ciclo de 470 a 498.
- El cuanto efectivo es el pedido tal cual (32, 64, 128, 256 y 1024 cuadros a 48 kHz, o sea 0,67, 1,3, 2,7, 5,3 y 21,3 ms) mientras `min-quantum` sea 32. Con `min-quantum` 1024 el pedido de 128 da `size` 470: el grafo ignora el pedido.
- La demora informada (`delay`) es 0 en todas las corridas, igual que `queued` 0 y `buffered` 27 o 28: el sumidero nulo no informa demora de dispositivo. Con una placa real ese campo dirá algo distinto y esta medición no lo cubre.
- El valor de siempre (128 cuadros a la frecuencia del flujo, 22.050 Hz) pedía 128/22050 y daba el mismo grafo que 256/48000 (`size` 118, medido el 2026-11-16). Por eso el valor por omisión que mide este documento ya era el de 256.

## Corridas cortas (60 focos, sin carga)

Cifras de las tres corridas juntas (n entre 218 y 224) para 32, 64, 128 y 256, y de la corrida única para 1024 y el control. «Entregado» es el primer callback que copia muestras de la frase nueva; «audible» incluye el retardo hasta el monitor del sumidero. Ambos desde la orden a la voz.

- 32: a primer cuadro entregado p50 4,36 ms, p95 4,67 ms; a primer cuadro audible p50 4,77 ms, p95 5,07 ms. Callbacks tardíos por corrida: 19, 16 y 18.
- 64: entregado p50 4,80 ms, p95 5,33 ms; audible p50 5,21 ms, p95 5,72 ms. Tardíos: 5, 6 y 9.
- 128: entregado p50 3,84 ms, p95 5,18 ms; audible p50 5,56 ms, p95 6,90 ms. Tardíos: 20, 2 y 1.
- 256: entregado p50 2,15 ms, p95 5,29 ms; audible p50 6,41 ms, p95 9,64 ms. Tardíos: 0, 0 y 0.
- 1024: entregado p50 11,05 ms, p95 20,87 ms; audible p50 15,44 ms, p95 24,94 ms. Tardíos: 0.
- Control (`min-quantum` 1024, pedido 128): entregado p50 10,72 ms, p95 20,29 ms; audible p50 15,12 ms, p95 24,69 ms. Tardíos: 0. Es lo mismo que pedir 1024.
- Subcorridas: cero en todas las corridas cortas.
- Lectura: de 1024 a 256 el primer cuadro audible baja de 15,4 a 6,4 ms (p50) y de 24,9 a 9,6 ms (p95). De 256 a 128 la mediana baja 0,9 ms y el p95 2,7 ms; de 128 a 32, otro ~0,8 ms de mediana. La orden a primer PCM escrito no depende del ciclo (p50 de 110 a 173 µs). Los valores 32 y 64 tienen cortes ya en la corrida corta, así que no entraron a diez minutos. El 128 también los tuvo (con 20, 2 y 1 tardíos) y se midió igual como el siguiente por debajo del elegido.

## Diez minutos, unos 1200 focos

Subcorridas y tardíos del cierre de `hablar-foco` (`audio_cortes`).

- Sin carga. 256: 0 y 0. 128: 0 y 1. Con el criterio estricto, 256 pasa y 128 no, por un solo callback tardío.
- Dos bucles de CPU. 256: 0 y 963. 128: 0 y 1996 (repetida: 0 y 1993). 64: 0 y 3725.
- Cuatro bucles de CPU (todas las vCPU saturadas). 128: 768 y 6636. 256 (valor por omisión del binario): 451 y 6310. 512: 188 y 6107. 1024: 133 y 6095.
- Los callbacks confirman que con cuatro bucles el grafo se atrasa: a 256 deberían ser unos 114.000 en 610 s y fueron 66.800; a 1024, unos 28.600 y fueron 20.800. Con dos bucles o sin carga cuadran (113.692 y 114.188 a 256).
- Los tardíos con cuatro bucles son casi iguales para todos los valores (de 6.095 a 6.636): no los causa el tamaño del ciclo sino que el hilo de audio, sin prioridad de tiempo real, espera su turno de CPU. Las subcorridas sí bajan con el ciclo mayor, pero no llegan a cero ni con 1024.

## Elección

Ningún valor cumple el criterio bajo carga en esta VM: ni 1024 con la CPU saturada, ni 256 con dos bucles. Sin carga, 256 es la cifra más baja con cero cortes en diez minutos (128 tuvo uno). Por lo tanto el valor por omisión queda en 256 cuadros a 48 kHz (5,3 ms): la menor cifra que pasa el criterio donde se puede pasar. Es el mismo grafo que ya se obtenía con 128/22050; la decisión 0057 lo escribe a 48 kHz para que no cambie con la frecuencia de la voz. Con dos bucles es también el valor con menos tardíos entre los medidos (963 contra 1996 y 3725) y sin subcorridas.

## Lo que tendría que configurar el usuario

El pedido de `node.latency` solo baja el ciclo si el grafo lo permite. PipeWire ajusta el cuanto entre `default.clock.min-quantum` y `default.clock.max-quantum`; un pedido menor que el mínimo no se obtiene. En la VM la regla `cpu.vm.name` lleva el mínimo a 1024 y el lector no cambia nada. En una máquina real con el mínimo de fábrica (32), 256 se obtiene tal cual. Si el grafo del sistema tiene un mínimo más alto, el usuario tiene que bajarlo en su configuración de PipeWire (por ejemplo un archivo en `~/.config/pipewire/pipewire.conf.d/` con `context.properties = { default.clock.min-quantum = 256 }`, o `clock.force-quantum` con `pw-metadata`), y en una máquina virtual anular además la regla `cpu.vm.name`. El lector no lo fuerza: el grafo es de todos los programas de audio del usuario. `blindtext diagnostico hablar-foco` imprime `cuanto_efectivo` para ver qué obtuvo.

## Límites

- Es una VM con sumidero nulo, no una placa real. El sumidero no informa demora (`delay` 0) y no tiene búfer de dispositivo; en hardware real el primer cuadro audible será mayor y la demora informada, distinta de cero.
- No hay audio: los cortes son los que cuenta el callback. Un hueco audible no se escuchó.
- Sin tiempo real: la VM no deja `SCHED_FIFO`. Con tiempo real en una máquina real los tardíos bajo carga serían otros; esta medición no dice cuántos. La carga es sintética (bucles de CPU con la misma prioridad), más dura que un escritorio normal, y las vCPU se compartían con otros trabajos de la VM.
- Una corrida larga por valor y carga (dos para 128 con dos bucles). La serie D128 corrió entre las 22:25 y las 22:35 (hora de la Mac), y entre las 22:29 y las 22:32 la VM estuvo en los e-cores del anfitrión por un cambio de afinidad que se revirtió; por eso se repitió (F128) y dio lo mismo (1993 tardíos contra 1996).
- Las cargas de dos bucles y sin carga se agregaron después del criterio, al ver que con cuatro bucles ningún valor pasaba. El criterio no cambió (cero cortes).
- No se probó con otros flujos de audio en el mismo grafo.

## Reproducción

1. `cargo build --release -p arranque` en la VM, después de `scripts/vm.sh sincronizar`.
2. Corta: `BLINDTEXT_MIN_QUANTUM=32 scripts/medir-series-hablar-foco.sh --eventos 60 DIR "L256@RUTA_BINARIO@--latencia 256 --latencia-base 48000"` y `scripts/analizar-series-hablar-foco.py DIR/L256-*.txt`.
3. Larga: cuatro o dos bucles `sh -c 'while :; do :; done'` en segundo plano y `BLINDTEXT_MIN_QUANTUM=32 scripts/medir-series-hablar-foco.sh --eventos 1200 DIR "ETIQUETA@RUTA_BINARIO@OPCIONES"`; matar los bucles por pid al terminar. Todo dentro de `flock ~/verificar.cerrojo nice -n 19`.
