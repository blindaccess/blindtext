# Primeros tramos de Daniela y huecos de salida

Sonda de laboratorio sobre `2aa608a`, en Debian 13, VM 201,
con ONNX Runtime 1.31.1, Daniela High, dos hilos y ruido cero.
Se usó el mismo binario en las ocho sesiones, con una tecla
de corte cada 2600 ms, focos GTK y un sumidero privado. Se
recorrieron los perfiles en orden directo e inverso. El
techo fue 128 y el margen de solape fue 16.

| Primer tramo / piso | Ventanas con hueco de al menos 100 ms | Mayor hueco | p50 del inicio por serie | Subcorridas totales |
| --- | ---: | ---: | ---: | ---: |
| 2 / 64 | 36/36 | 272,94 ms | 125,98–192,33 ms | 451 |
| 2 / 32 | 36/36 | 155,43 ms | 131,07–170,98 ms | 264 |
| 4 / 32 | 35/36 | 143,40 ms | 132,20–191,59 ms | 243 |
| 8 / 32 | 5/36 | 128,84 ms | 145,39–233,89 ms | 197 |

El p50 parte del foco recibido y termina en el primer cuadro
con señal del callback para cada botón largo. El recuento de
huecos usa las ventanas alineadas con las marcas de corte y
la señal del monitor. Se registraron 17 inicios de botón por
serie y cero marcas perdidas. Las ocho capturas cerraron con
cuadros completos.

Desde el fin de encolar el primer tramo hasta el PCM del
segundo transcurrieron 251–255 ms de mediana con el perfil
2/64. Aplicando la duración nominal a 22.050 Hz, el primer
tramo daba una reserva de −232 a −228 ms. Con 8/32 dio de
−93 a −78 ms. La medición del anillo de voz y los huecos del
monitor coinciden en el sentido del cambio. Sus relojes
relativos por frase impiden asignar cada hueco a un tramo.

8/32 redujo los huecos largos y aumentó la demora inicial
observada. La dispersión de dos corridas por perfil impide
validar un costo de hasta 20 ms. La variante queda como
sonda. f12.014 y f12.017 siguen parciales.

Resumen, alineación,
parche, [guion de ensayo](medir.sh) y
trazas. Para regenerar el resumen, copiar
`corte-interno.json` junto con las trazas y ejecutar
`resumir.py` con ese archivo y el `medir-silencios.py`
del banco de corte anterior.

Las capturas completas quedan en `/home/blindtext/blindtext-1127-comparar-tramos.wUkmhbog` en la VM. Target limpio.
