# Primer y segundo tramo de Daniela en la VM

Banco de memoria en Debian x86_64, con ONNX Runtime 1.31.1, dos hilos,
margen de 16 cuadros y techo de 128. Los dos ruidos del JSON temporal
quedaron en cero. Tres repeticiones de cada frase después de calentar cada
proceso. El corte, el anillo del lector y el sumidero pertenecen a otra prueba.

La reserva de tiempo es la duración del primer tramo menos el intervalo de
entrega del primero al segundo. La tabla presenta las medianas de la frase
media. Una reserva negativa indica que, al ritmo de consumo del PCM, el
primer tramo se habría agotado antes de que llegara el segundo.

| Primer tramo / piso | Primer PCM (ms) | Reserva (ms) |
| --- | ---: | ---: |
| 2 / 64 (perfil actual) | 74,02 | −226,65 |
| 8 / 32 | 92,73 | −71,96 |
| 16 / 32 | 116,47 | −16,62 |
| 24 / 32 | 139,58 | 31,87 |
| 32 / 32 | 159,57 | 82,33 |

La falta de PCM en el perfil actual también dio 224,28 ms en la frase
larga. Coincide en orden de magnitud con los silencios detectados en el
monitor durante la tanda de corte. El banco mide el tiempo de inferencia
y la entrega en memoria. Queda por contrastar cada perfil con el lector
y PipeWire en la ruta completa.
[Capturas de corte y eco](../2026-11-23-corte-y-eco-daniela/README.md).

Para reproducir, aplicar `instrumentacion.patch` en una copia descartable
y ejecutar el banco con cada perfil del cuadro. La columna
`intervalo_1_2_ns` registra el intervalo pedido y `muestras_1` registra
cuántas muestras llegaron en el primer tramo.

```sh
git apply /ruta/experimentacion/instrumentacion.patch
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example banco_piper -- "$onnxruntime" "$json_con_ruido_cero" "$encoder" "$decoder" \
  3 --perfil 2,24,32,128,16
```

Para los restantes perfiles de la tabla se sustituyen el segundo y tercer
valor, que corresponden al tamaño inicial y al piso.

## Contraste con el lector y PipeWire

Una corrida aislada por perfil, en el orden 2/64, 24/32 y 16/32. Se usó
la misma revisión de fuentes preincremento que pasó el integrador de
1.02.42. Para cada opción experimental se modificaron las constantes del
primer tramo y el piso en una copia descartable. Techo, modelo, corte,
frecuencia del grafo y herramientas de captura fueron los mismos.

| Primer tramo / piso | Mediana al primer cuadro de los anuncios de botón | Ventanas con hueco de al menos 100 ms | Subcorridas |
| --- | ---: | ---: | ---: |
| 2 / 64 | 123,58 ms (22 anuncios) | 22/22 | 271 |
| 16 / 32 | 165,34 ms (22 anuncios) | 0/22 | 40 |
| 24 / 32 | 205,02 ms (21 anuncios) | 0/22 | 5 |

El criterio de ventanas y la alineación son los del informe de corte.
Las subcorridas cuentan callbacks con relleno durante una frase pendiente.
Cero huecos de 100 ms admite huecos más breves. Ambas opciones
experimentales retrasaron el inicio. Son tres corridas con un orden fijo
en la VM. Falta replicar en orden alternado y en la PC de uso habitual.
Inicio de anuncios.
Silencios por perfil.
Marcas y alineación por tecla.

Los PCM originales se conservan en la
tanda `~/blindtext-1123-tramos-audibles.t2oLqjIF` de la VM. Los perfiles
experimentales se compilaron en esa copia privada. El target se limpió
al final de cada tanda.
