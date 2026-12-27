# Tono de Daniela en el trabajador del lector

Debian 13, VM 201, dos hilos de inferencia, ONNX Runtime
1.31.1 y Rubber Band 3.3.0 del paquete `librubberband2`.
Se ensayó la revisión `e9a476ae` con el motor del lector,
el anillo de PCM y el paquete privado de Daniela.
Se fijaron las escalas de ruido de la voz en cero.
Cada tono se midió en un proceso independiente.

| Tono | F0 de la frase | F0 del clip de «a» | Primer PCM de la frase | Primer PCM del clip |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 181,97 Hz | 173,34 Hz | 94,26 ms | 1,06 ms |
| 125 | 227,84 Hz | 218,10 Hz | 127,09 ms | 1,10 ms |
| 80 | 145,41 Hz | 138,40 Hz | 127,32 ms | 1,06 ms |

La frase produjo 68.608 muestras y el clip 6.144, ambas a
22.050 Hz, en los tres tonos. A 100 el motor reprodujo las
mismas muestras del clip original. La sonda cortó una
orden larga después del primer PCM y repitió el clip y la
frase. Ambas coincidieron bit a bit con sus respectivas
capturas anteriores al corte, en los tres tonos.

El primer ensayo con vaciado de entrada vacía produjo una
salida corta a 80. El ensayo final usa un margen de
silencio a la entrada del DSP para dejar salir la cola del
filtro. Limita el PCM recuperado a la cantidad original de
muestras. Para el tono modificado, el decodificador usa
primer tramo de hasta 10 cuadros y piso de 16. Con el
perfil de 2/64, el primer PCM de la frase a 125 tardó
351,34 ms en el ensayo inicial. El valor de 127,09 ms
corresponde a una corrida con el perfil final.
[Notas de integración de Rubber Band](https://www.breakfastquay.com/rubberband/integration.html).

Medimos el primer bloque del anillo en memoria. La F0 se
estima por autocorrelación normalizada en ventanas de
40 ms con avance de 10 ms. Quedan por medir los
percentiles de primer audio y por hacer la evaluación de
escucha del usuario.

## Repetición

Preparar un directorio privado con `repo/` en la revisión
indicada. Dejar allí `repetir.sh` y copiar `sonda.rs` como
`repo/crates/infraestructura_voz/examples/blindtext-sonda-tono.rs`.
Con las dependencias instaladas en las rutas del guion,
ejecutar lo siguiente desde ese directorio.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  bash repetir.sh /ruta/absoluta/paquete
python3 comparar_frecuencia.py pcm/voz-{100,125,80}.f32le
python3 comparar_frecuencia.py pcm/a-{100,125,80}.f32le
```

Limpiar el target propio con
`cargo clean --target-dir /ruta/al/directorio/target` desde
`repo/`. El PCM de la voz y del paquete queda fuera del
repositorio.
Salida de la sonda · Resultados de F0 ·
SHA-256 de las entradas.
