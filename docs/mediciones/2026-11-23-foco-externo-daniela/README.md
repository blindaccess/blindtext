# Inicio externo de los anuncios de foco

Se hicieron seis corridas en GNOME privado en Debian x86-64, VM 201,
con el mismo arnés y cambios de foco cada 3,8 s. El orden fue eSpeak,
Daniela 24/32, Daniela 16/32, Daniela 16/32, Daniela 24/32 y eSpeak.
El primer valor de cada perfil es el tamaño inicial del tramo y el
segundo es su piso. Cada serie aportó los primeros ocho focos a
partir del primer botón Aceptar. Las dos transiciones adicionales de
cada serie se conservaron como comprobación del emparejamiento.

| Motor | Inicios válidos | p50 externo | p95 externo | Subcorridas por serie | Callbacks tardíos por serie |
| --- | ---: | ---: | ---: | ---: | ---: |
| eSpeak | 16/16 | 11,972 ms | 20,308 ms | 0 y 0 | 0 y 0 |
| Daniela 16/32 | 15/16 | 125,309 ms | 223,864 ms | 28 y 24 | 18 y 16 |
| Daniela 24/32 | 16/16 | 149,977 ms | 202,753 ms | 2 y 4 | 18 y 12 |

Los percentiles usan rango cercano. Con este tamaño de muestra, p95
es el máximo. En los 15 focos correspondientes válidos en las tres
condiciones, los p50 se mantienen y el p95 de Daniela 24/32 queda en
202,100 ms. En esta tanda, 24/32 tardó 24,668 ms más en la mediana que
16/32 y tuvo menos subcorridas. Los contadores abarcan toda la corrida.

## Asociación y descarte

El reloj externo empieza en el evento del observador AT-SPI. El
auditor une ese evento con la causa del mismo control por identidad,
orden y reloj. El residuo máximo de esa alineación fue de 0,298 ms en
las seis series. Mide el primer tramo con señal del monitor estéreo
del sumidero nulo. Para aceptarlo exige 100 ms sin señal antes del
evento y que el tramo comience a no más de 50 ms del primer cuadro
interno alineado. Si el primer tramo falla, la muestra queda fuera.
La métrica termina en el monitor de laboratorio. La salida del
dispositivo físico requiere su propia medición.

La muestra excluida fue el primer Aceptar de la primera corrida
Daniela 16/32. El primer tramo aparece a 290,121 ms y difiere en
73,426 ms del primer cuadro interno alineado. El CSV conserva la
fila y el motivo, con latencia externa vacía. Las 47 muestras válidas
tuvieron un borde de PCM corroborado. El PCM se coteja por orden de
tramo y duración con una calibración local cuando coinciden los
conteos. Ese criterio tolera saltos del reloj de captura que impiden
convertir toda la grabación con un único desfase. En el piloto de
1,4 s, este método descartó 10 de 10 focos de Daniela por audio
previo, corroborado también en PCM.

## Reproducción

Los PCM originales y los archivos de cada captura se conservan en
`/home/blindtext/blindtext-1123-alternado.Ma3aiX8y/trazas` en la VM.
Con Python 3.10 o posterior, ejecutar desde el directorio del informe.

```sh
python3 -B f12-040-pruebas-foco.py
capturas=/home/blindtext/blindtext-1123-alternado.Ma3aiX8y/trazas
python3 -B f12-040-foco-externo.py --eventos 8 --csv \
  "$capturas"/foco-{espeak-16,daniela-16,daniela-24}-{1,2} > foco-externo.csv
python3 -B f12-040-foco-externo.py --eventos 8 \
  "$capturas"/foco-{espeak-16,daniela-16,daniela-24}-{1,2} > foco-externo.json
```

Resultado por foco · Anclaje por serie
