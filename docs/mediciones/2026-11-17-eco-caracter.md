# eco de carácter: inmediato contra confirmado (f08.052)

Medición del eco de carácter de `blindtext diagnostico hablar-foco` en la VM de pruebas. Compara los dos modos del escenario del hito 1: decir el carácter apenas llega la tecla (`inmediato`) o esperar el evento `object:text-changed:insert` del objeto enfocado (`confirmado`).

## Qué se midió

- La latencia de **tecla a primer cuadro audible del eco**: la marca `tecla_llegada` la escribe el hilo de entrada al cortar, y `primer_cuadro_audible_eco` la escribe el callback de audio cuando copia la primera muestra distinta de cero de ese carácter. La diferencia es el total que imprime `blindtext diagnostico latencia` como `eco_total`.
- Si el eco de un carácter empezó a sonar después de la tecla siguiente. Las teclas van cada 83 ms (12 por segundo): un total mayor que ese intervalo significa que el eco llegó tarde.

## Cómo se midió

- VM blindtext-pruebas (Debian 13, kernel 6.12, 4 vCPU, GNOME headless), el binario de depuración de la rama, pipewire privado con sumidero nulo y espeak-ng.
- Aplicación GTK4 de prueba con el foco fijo en su entrada y sin escribir desde la aplicación (`SOLO_ENTRADA=1` en `scripts/prueba-aplicacion-gtk.py`).
- Teclado virtual de Mutter (`scripts/teclado-virtual-gnome.py`): con SIGUSR2 teclea 24 letras `a` a `x` a 12 por segundo, con `ECO_TECLAS=24`.
- `scripts/pruebas-eco.sh --series 3 --teclas 24` corre tres series de cada modo, alternadas: inmediato, confirmado, inmediato, confirmado, inmediato, confirmado. Cada serie es una corrida nueva de `scripts/pruebas-hablar-foco.sh` con `--eco inmediato` o `--eco confirmado`.
- Cada serie usa 24 caracteres. Cada modo suma 72 ecos.

## Resultados

Por serie, en milisegundos (`p50`, `p95`, `p99`):

- inmediato, serie 1: 13,6 / 25,2 / 26,0
- confirmado, serie 1: 15,4 / 24,7 / 24,7
- inmediato, serie 2: 15,3 / 24,5 / 25,4
- confirmado, serie 2: 15,3 / 24,3 / 24,4
- inmediato, serie 3: 14,9 / 25,6 / 25,8
- confirmado, serie 3: 14,5 / 24,6 / 25,5

Resumen por modo (mediana de las tres series y peor serie):

- inmediato: p50 14,9 ms (peor 15,3), p95 25,2 ms (peor 25,6), p99 25,8 ms (peor 26,0).
- confirmado: p50 15,3 ms (peor 15,4), p95 24,6 ms (peor 24,7), p99 24,7 ms (peor 25,5).
- ecos después de la tecla siguiente: ninguno en los dos modos, 0 de 72 en cada uno.
- causas completas: 24 de 24 en cada una de las seis series.

## Interpretación

Los dos modos están en el mismo orden: unos 15 ms de mediana y unos 25 ms en el p95, muy por debajo de los 83 ms entre teclas. Ningún eco quedó atrás ni siquiera en el p99, así que a 12 caracteres por segundo los dos sostienen el ritmo.

La diferencia entre modos es de menos de 1 ms, dentro de la variación entre series: en `inmediato` una serie dio p50 de 13,6 ms y otra 15,3 ms, y en `confirmado` el p95 fue igual o mejor que el de `inmediato` en las tres series. No hay un costo de latencia medible por esperar el texto insertado: en GTK4 el evento de inserción sale antes del cuadro siguiente.

`confirmado` tiene además una ventaja de fidelidad: dice lo que la aplicación insertó. `inmediato` dice el carácter de la tecla aunque la aplicación no lo haya insertado (por ejemplo, un atajo con Control, o una tecla que el campo ignora), y no distingue un carácter repetido de uno que no entró.

## Recomendación

Dejar `confirmado` como modo por omisión, que es el valor que quedó en la rama: no cuesta latencia en la medición y nunca dice un carácter que no se insertó. `inmediato` queda disponible para el día en que una aplicación no emita `text-changed:insert`; `no` apaga el eco.

## Límites

- La medición es de la VM, en depuración, con una sola aplicación GTK4 y sin carga de fondo. Las cifras de la Mac o de un equipo de escritorio no tienen por qué coincidir.
- Cada serie usa 24 caracteres y las letras se repiten entre series; no se probaron acentos ni caracteres de varios bytes.
- Que el eco sea inmediato depende de que el lazo se despierte al publicarse la trama: lo hace `ClienteEntrada::registrar_consumidor`, que se agregó en esta tarea y tiene una prueba propia. Sin ese despertar el lazo esperaba hasta su tope de 100 ms y la mediana de `inmediato` habría rondado los 50 ms.
- Un campo de contraseña no se probó con teclado virtual: la guarda es de rol (`CampoDeContrasena`) y tiene prueba unitaria de la función que decide si hay eco. En una contraseña no se dice el carácter, no se cuentan las teclas y los eventos de inserción se ignoran sin contarse.
