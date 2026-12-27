# Precalentado al activar una ventana (f06.035)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release, aplicación GTK4 y el guion `scripts/pruebas-hablar-foco.sh`.

## Qué se implementó

- Al llegar a la tanda un `window:activate` (`Window`/`Activate`) y si no hay un lote de foco en curso, el lazo arranca un lote de precalentado sobre el objeto enfocado de esa ventana si el espejo ya lo conoce y está dentro de ella; si no, sobre la ventana misma. El lote sube por los padres, así que deja al día el objeto y sus ancestros. No dice nada y avanza sin bloquear.
- El foco manda: un foco con precalentado en curso lo cancela y reutiliza su almacenamiento para el lote del foco. Un precalentado nunca corta ni demora la voz.
- Opción `--sin-precalentado` para comparar (apagado por omisión, ayuda en `mensajes`).
- Contadores nuevos en el cierre: `precalentados_iniciados`, `precalentados_completos`, `precalentados_cancelados`, y para comparar los focos, `focos_tras_precalentado` con `focos_tras_precalentado_primer_tiempo` frente a `focos_sin_precalentado` con `focos_sin_precalentado_primer_tiempo`.
- Con `--features contar-reservas` la línea `reservas_foco` sigue dando solo el calentamiento: 2 focos de 121 y de 120 con una reserva cada uno, máximo 1.

## El evento real

- Confirmado en la VM con la app GTK4: la señal es `Window`/`Activate`, con el detalle vacío. En una corrida de 15 eventos se vieron 3 activaciones y 2 desactivaciones.
- En este escritorio headless una ventana ya activa no vuelve a emitir la activación al pedirle `present()`: por eso el escenario de medición abre una ventana nueva por ciclo y además manda Alt+Tab con el teclado virtual.

## Cómo se midió

- App GTK4 (`ESCENARIO=ventanas`): abre una ventana nueva cada 1,2 s, cierra la anterior y enfoca su botón 200 ms después de activarse, así la activación llega antes del foco.
- `--activar-cada-ms 2500`: el guion manda Alt+Tab con el teclado virtual cada 2,5 s para sumar activaciones.
- 120 eventos por corrida, una con el precalentado por omisión y otra con `--sin-precalentado`.

## Resultados

Contadores del cierre:

- Con precalentado: focos 121; precalentados iniciados 19, completos 19, cancelados por un foco 0; focos después de un precalentado completo 19, de los cuales 14 se dijeron completos en el primer tiempo (74 %); focos sin precalentado 102, 77 en el primer tiempo (75 %); viajes 5; segundos tiempos dichos 30, descartados 15.
- Sin precalentado: focos 120; precalentados 0; focos sin precalentado 120, 90 en el primer tiempo (75 %); viajes 6; segundos tiempos dichos 30, descartados 14.

Latencias de evento de foco a primer cuadro audible:

- Con precalentado: p50 15,414 ms, p95 25,234 ms, p99 25,801 ms.
- Sin precalentado: p50 15,685 ms, p95 24,978 ms, p99 25,474 ms.

## Conclusión

El mecanismo funciona: en la corrida con precalentado se iniciaron y completaron 19 precalentados y los 19 focos que llegaron después contaron como «tras precalentado». Pero **no se mide ninguna mejora**: los viajes totales son casi los mismos (5 contra 6), la proporción de focos que se dicen completos en el primer tiempo es la misma (74 % contra 75 %) y las latencias quedan dentro del ruido (p50 0,27 ms mejor con precalentado, p95 0,26 ms peor).

La explicación más probable es la aplicación: cada ciclo abre una ventana nueva, así que el objeto que recibe el foco es nuevo y su lote tiene viajes igual; lo que el precalentado deja al día es la ventana y sus ancestros, que el lote del foco no vuelve a pedir. Con objetos repetidos (volver a una ventana ya conocida) el precalentado sí ahorraría los viajes del foco, pero este escenario headless no produce esas reactivaciones.

La versión final precalienta **solo la ventana activada**, con el bus y la ruta del evento de activación, sin buscar en el espejo el objeto enfocado dentro de ella: esa búsqueda recorre todos los objetos de todas las aplicaciones y arma una lista de ancestros por candidato, así que cuesta O(n) en el hilo del núcleo justo cuando está por llegar el foco (con un espejo de decenas de miles de objetos, como el de Firefox, son milisegundos) y además reserva memoria. Como el espejo se actualiza por eventos, el beneficio esperado es bajo: solo ahorra los viajes de los datos de la ventana que el espejo todavía no tenía.

## Límites

- GTK4 solamente: la receta del guion de `hablar-foco` es GTK4; GTK3 no se probó en este escenario.
- Una activación que llega en la misma tanda que un foco no precalienta: el foco manda y ya tiene su lote.
- Son cifras de la VM, con el sumidero nulo y sin sonido real.
- La búsqueda del objeto enfocado dentro de la ventana se sacó después de medir por su costo O(n) en el hilo del núcleo; el precalentado final cubre solo la ventana activada. No se volvió a medir: el cambio solo puede achicar el trabajo, no agregarlo.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM compilar `cargo build --release -p arranque --bin blindtext` con `flock ~/verificar.cerrojo` y `nice -n 19`.
2. `ESCENARIO_APP=ventanas scripts/pruebas-hablar-foco.sh --eventos 120 --intervalo-ms 1200 --activar-cada-ms 2500 --binario target/release/blindtext --salida SALIDA`.
3. Repetir con `--opciones "--sin-precalentado"` y comparar las líneas de cierre y `blindtext diagnostico latencia SALIDA`.
