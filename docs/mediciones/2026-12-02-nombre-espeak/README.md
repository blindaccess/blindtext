# Primer PCM al sintetizar el nombre del foco

El banco midió eSpeak NG en Debian con la voz habitual y bloques de
60 ms. Comparó el nombre aislado con la frase de foco completa.
Alternó el orden de ambas variantes y descartó ocho rondas de
calentamiento. Midió 120 órdenes por variante y caso.

| Caso | Mediana del nombre | Mediana de la frase | p95 del nombre | p95 de la frase |
| --- | ---: | ---: | ---: | ---: |
| Botón | 51,6 µs | 51,8 µs | 60,8 µs | 59,4 µs |
| Campo de texto | 54,0 µs | 54,4 µs | 57,8 µs | 56,6 µs |
| Botón con descripción | 55,8 µs | 55,7 µs | 58,3 µs | 61,2 µs |

La diferencia de medianas fue inferior a 1 µs en los tres casos.
La medición termina al recibir la primera muestra no nula y
excluye la cola del lector y PipeWire. f10.022 sigue abierto.

La prueba nativa de f10.001 comprobó que la operación de carácter
entrega PCM no nulo para `a`, `ñ` y `😀`, respeta la cancelación y
permite sintetizar otra vez después del corte. El símbolo se carga
cuando está disponible en la biblioteca instalada.

- [Banco](banco.rs)
- Mediciones
- [Cabecera de eSpeak NG 1.52](https://raw.githubusercontent.com/espeak-ng/espeak-ng/1.52.0/src/include/espeak-ng/espeak_ng.h)
