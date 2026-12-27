# Tamaño de los tramos de Daniela y tiempo real en la VM

Fecha: 2026-11-23. Medido por Claude en la VM 201 (Debian 13, cuatro vCPU, 3 GiB) con
`banco_piper` en release, ONNX Runtime 1.31.1 y los grafos `transmision/*.onnx` de Daniela High.
Cada línea es una repetición útil (la primera de cada perfil es calentamiento y no se muestra).
Perfil `hilos,primero,piso,techo,margen`; cuatro hilos, primer tramo 2 y margen 16 en los tres.

Orden: `perfil=4,2,PISO,TECHO,16 banco_piper ... 3 --perfil ...`.

## Resultados

Largo de frase, muestras a 22 050 Hz, primer PCM y total:

- Piso 4, techo 16 (los valores por omisión del flujo):
  - corta, 9 216 a 9 472 muestras (0,42 s): primer PCM 95 a 97 ms, total 1,09 a 1,10 s.
  - media, 29 952 a 31 232 (1,4 s): 102 ms, 3,94 a 4,12 s.
  - larga, 94 720 a 96 000 (4,35 s): 180 a 181 ms, 13,17 a 13,30 s. **Tres veces más lento que
    el audio.**
- Piso 16, techo 64:
  - corta: 94 ms, 0,32 a 0,37 s.
  - media: 103 a 155 ms, 1,36 a 1,40 s.
  - larga: 127 a 128 ms, 4,30 a 4,41 s. Casi a la par del audio.
- Piso 32, techo 128:
  - corta: 95 a 96 ms, 0,21 a 0,30 s.
  - media: 102 a 105 ms, 0,96 a 0,98 s.
  - larga: 128,6 ms, 2,52 a 2,53 s. **0,58 del tiempo real.**

## Conclusión

Lo entrecortado de Daniela por el sumidero (unos 60 a 70 ms de voz y 40 a 50 de silencio) no es
un límite de la VM: con los tramos por omisión, el costo fijo de cada corrida del decodificador
domina y la síntesis va tres veces más lenta que el audio. Con piso 32 y techo 128 la frase larga
se genera en 0,58 del tiempo real y el primer PCM no empeora (95 a 129 ms en los tres perfiles).
Es lo que falta para f12.014 (ajustar los tramos según la velocidad medida). Siguiente paso:
cambiar los valores por omisión del flujo, o hacer que el ritmo adaptable los agrande cuando la
producción no alcanza, y repetir la captura por el sumidero.

## Por el sumidero, con `piper_salida_nula`

Misma frase de unos 18 s, grabada del monitor del sumidero nulo a 48 kHz y medida en ventanas de
20 ms por encima de -50 dBFS:

- Tramos 2, 4 y 16 cuadros, anillo de 16 bloques de 64 muestras y dos hilos (lo que tenía la
  sonda): unos 60 a 70 ms de voz y 40 a 50 de silencio, todo el tiempo.
- Tramos 2, 32 y 128, mismo anillo y dos hilos: unos 400 ms de voz y 140 de silencio. El hueco es
  lo que tarda el tramo siguiente: el anillo guarda 46 ms y un tramo de 128 cuadros son 1,49 s.
- Tramos 2, 32 y 128, anillo de 1024 bloques (más de un tramo entero) y cuatro hilos: **voz
  continua**, 17,86 s, ningún silencio de 200 ms o más; los que quedan, de 140 ms como mucho, son
  las pausas de las comas. 395 008 muestras aceptadas y copiadas.

Para el lector: además de tramos grandes, el anillo de Daniela tiene que poder guardar más de un
tramo, para que el audio salga de lo ya escrito mientras el decodificador calcula el siguiente.
La sonda sigue terminando con «el grabador terminó sin confirmar un cierre completo» aunque el
audio llega entero; es del cierre del grabador, anotado por DeepSeek, sin resolver.

## Hilos de ONNX y cortes del sumidero

El usuario oyó cortes muy breves en la grabación «continua». Eran reales: 61 a 66 rellenos de
21,3 ms (un cuanto del grafo, 1024 cuadros a 48 kHz) con ceros exactos dentro de la frase, la
mayoría en el primer segundo y medio. No era el tamaño de los tramos (con piso 64 seguían 61) sino
la CPU: la VM tiene cuatro vCPU pero `cpulimit: 2`, y con cuatro hilos de ONNX el hilo de
PipeWire se quedaba sin turno.

Misma frase, tramos 2/64/128 y anillo de 1024 bloques, contando ceros exactos de 1 ms o más:

- cuatro hilos: 61 cortes;
- dos hilos: **0 cortes**, 17,61 s de voz;
- un hilo: **0 cortes**, 17,86 s de voz.

Regla para el lector: los hilos de inferencia de Daniela no pueden ocupar toda la CPU que tiene la
máquina; tiene que quedar lugar para el hilo de audio. En la VM, dos hilos. En la PC del usuario
hay que medirlo (f12.023, f12.043). La sonda queda con dos hilos, piso 64 y techo 128.
