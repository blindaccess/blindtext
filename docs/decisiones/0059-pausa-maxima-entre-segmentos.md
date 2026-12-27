# 0059: pausa máxima entre segmentos, por límite de las corridas de ceros exactos

Escala: f10.021, sobre `infraestructura_voz` (`RecorteSilencioFinal`) y las opciones del lector y de `diagnostico hablar-foco`. Medición en `docs/mediciones/2026-11-20-pausa-entre-segmentos.md`.

## Problema

Dentro de una presentación («Recordar, casilla de verificación, no marcada», «lista. Primera, elemento de lista, uno de tres») espeak-ng deja en cada coma una pausa de cláusula de unos 160 ms de ceros exactos (decisión de f10.020 y `2026-11-18-hueco-continuacion.md`). El usuario quiere poder acortarla sin tocar las pausas cortas entre palabras.

## Decisión

1. El mecanismo es el mismo estado que ya recorta el silencio final: `RecorteSilencioFinal` gana un tope opcional, `con_maximo_interior`. Cada corrida de muestras exactamente cero que sigue a una muestra con señal deja de contarse al llegar al máximo; lo que sobra no se escribe. No reserva memoria (es un contador y una comparación por muestra), no bloquea y no escribe registros. Funciona con el recorte final activado o no.
2. No se toca nada antes de la primera muestra con señal (eso es del recorte inicial) ni ninguna muestra con señal. Una corrida menor o igual al máximo sale entera, así que las pausas entre palabras (mucho más cortas que cualquier máximo razonable) no cambian.
3. Opción `--pausa-maxima-ms MS`, de 10 a 2000, en el lector y en `diagnostico hablar-foco`, junto a `--pausa-final-ms`. Texto de ayuda en `mensajes::hablar_foco`. En el motor, `ConfiguracionEspeak::pausa_maxima: Option<Duration>`, validada en el mismo rango.
4. El valor por omisión del lector es **60 ms**, elegido de oído por el usuario el 2026-11-20 tras escuchar los WAV de `~/Downloads/blindtext-pausas/` (natural, 160, 120, 80 y 40 ms). En el motor (`ConfiguracionEspeak`) el valor por omisión sigue siendo «sin máximo»: el lector lo fija en su composición. El usuario pidió además poder personalizarlo: hoy con `--pausa-maxima-ms`, y como preferencia del archivo de configuración cuando exista (f31.001, f31.010).

## Descartado

- Un parámetro de espeak: la interfaz tiene `espeakWORDGAP` (pausa entre palabras), pero ese ajuste mueve las pausas entre palabras, que se quieren intactas, y no hay un parámetro que acorte la pausa de cláusula de la puntuación; no se probó otra cosa porque el recorte en el hilo de voz resuelve el caso sin efectos laterales. Quitar la coma del texto cambiaría lo que se dice y el ritmo.
- Un umbral de amplitud en lugar de ceros exactos: arriesga comerse el final de las palabras. Con ceros exactos nunca se pierde sonido; espeak entrega la pausa de cláusula como ceros exactos (medido: las pausas de cláusula son corridas de ceros exactos de 120 a 349 ms).
- Recortar en el productor o en el callback de audio: ahí el recorte de sonido tendría que decidir con el bloque ya publicado. En el hilo de voz el dato todavía se está escribiendo.

## Límites

- Las corridas de ceros dentro de las palabras llegan a 38 ms y las pausas entre palabras a 48 y 55 ms (medición): un máximo de 40 ms ya acorta algunas de estas últimas, y por debajo de 38 ms tocaría cierres de oclusivas. El mínimo de la opción es 10 ms y los WAV empiezan en 40 ms.
- Solo actúa sobre el audio de espeak. Las dos partes de un foco siguen separadas por el hueco de entrega que ya se medía; el máximo no lo mueve (eso no era pausa de cláusula).

## Revertir

Pasar `--pausa-maxima-ms 2000` (en la práctica, la pausa natural) o volver `PAUSA_MAXIMA_POR_OMISION_MS` a `None` en `ConfiguracionLector`. Para quitarlo del código: borrar `con_maximo_interior`, el campo `maximo`, `ConfiguracionEspeak::pausa_maxima` y la opción.
