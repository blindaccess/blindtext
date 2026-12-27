# Corte y eco con Daniela y eSpeak en Debian

VM 201 x86_64, base 1.02.41 más la selección de voz del diagnóstico, compilada
en release. Se hicieron doce corridas en GNOME privado. Por escenario se usó
el orden eSpeak, Daniela, Daniela, eSpeak, con doce teclas por corrida. El
diagnóstico confirmó el motor efectivo y las capturas cerraron con estado 0.
En cada serie se solicitó latencia de 256 cuadros a 48 kHz. Para las series
finales se limpiaron las variables SSH antes de iniciar el compositor y se
cerró el lector por Insert+Q. Dos intentos iniciales fallaron al crear la
sesión de teclado de Mutter.

## Latencia interna por causa

En corte se mide desde la tecla recibida hasta que el callback observa el
cambio de generación. Esa marca existe incluso si había silencio. En eco se
mide desde la tecla recibida hasta el primer cuadro no nulo atribuido a esa
causa en el callback. El plazo es la llegada de la tecla siguiente. Las dos
últimas teclas, una por serie, quedan fuera del denominador del plazo.

| Escenario | Voz | Marcas finales | p50 / p95 (ms) | Antes de la próxima tecla |
| --- | --- | ---: | ---: | ---: |
| Corte | eSpeak | 24/24 | 9,05 / 20,48 | |
| Corte | Daniela | 24/24 | 11,72 / 20,31 | |
| Eco cada 667 ms | eSpeak | 23/24 | 12,04 / 20,97 | 22/22 |
| Eco cada 667 ms | Daniela | 24/24 | 73,77 / 83,73 | 22/22 |
| Eco cada 83 ms | eSpeak | 24/24 | 12,41 / 25,52 | 22/22 |
| Eco cada 83 ms | Daniela | 5/24 | 95,60 / 284,55 | 2/22 |

Las medianas de eco rápido de Daniela solo representan los cinco casos con
marca final. En foco, el piloto anterior dio 8,64 ms para eSpeak y 82,93 ms
para Daniela al restringir a diez anuncios correspondientes. Son marcas
internas y la serie de Daniela registró subcorridas.
[Piloto de foco](../2026-11-23-foco-daniela/README.md).

## Grabación externa y silencios

El analizador externo de corte obtuvo nueve asociaciones de eSpeak y 24 de
Daniela. Las medianas crudas fueron 4,59 y 19,82 ms. La cobertura desigual
impide tomar esas medianas como una comparación pareada. En eco lento,
una asociación externa eSpeak de 10,99 s tomó un sonido posterior. El pico
queda en el JSON para revisión y carece de marca interna de eco para
esa tecla. No se aplicaron plantillas eSpeak al eco de Daniela.
Corte externo · Eco lento externo.

En las ventanas internas de habla de las dos series de corte se observó un
tramo sin señal de al menos 100 ms en 22 de 22 órdenes de Daniela por serie.
Los huecos fueron de 209 a 273 ms y empezaron en mediana unos 27 ms después
de la primera muestra. Se buscaron tramos separados dentro de la ventana
desde etapa 8 hasta la siguiente etapa 5 o 102, con margen de 10 ms en cada
borde. Se alinearon relojes con la mediana de los pares
`tecla.ns - marca 101.nanos`. En las 48 ventanas de eSpeak no hubo huecos
de ese tamaño. Las subcorridas del callback cuentan relleno una vez publicado
el primer bloque. La atribución de cada hueco a una inferencia concreta
requiere marcas de publicación por tramo. El PCM original se conserva en
`/tmp/blindtext-f12040.RdexOsBS/limpia` de la VM.

## Repetir el análisis de las causas

Desde este directorio, con Python 3.10 o posterior.

```sh
python3 f12-040-pruebas-marcas.py
python3 medir-silencios.py
python3 f12-040-auditar-marcas.py --escenario corte series/corte-{espeak,daniela}-{1,2}
python3 f12-040-auditar-marcas.py --escenario eco15 series/eco15-{espeak,daniela}-{1,2}
python3 f12-040-auditar-marcas.py --escenario eco12 series/eco12-{espeak,daniela}-{1,2}
```

Las mediciones preceden al cambio de ocupación de anillo `4dfab11`. Excluyen
flechas según lo pedido. f12.040 sigue parcial mientras se termina de
contrastar la salida externa de Daniela y se mide en la PC del usuario.
