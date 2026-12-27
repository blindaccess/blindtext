# Primer PCM de Daniela tras el reposo

El banco permite esperar de 1 a 60 segundos después del calentamiento y antes
de cada observación. Agrega `reposo_ns` con la espera medida por reloj monotónico.
El tiempo al primer PCM empieza al terminar esa espera. Al omitir la opción,
el comando y la cabecera CSV conservan el comportamiento previo.

## Piloto de cuatro procesos

Mac ARM64, Rust 1.100.0 release y ONNX Runtime 1.31.1. Se usó el mismo par ONNX
y un JSON temporal con los dos ruidos en cero. Cada proceso calentó las sesiones
con una pasada por largo y registró una observación corta, una media y una larga.
El perfil de inferencia fue dos hilos compartidos, primer tramo de 2 cuadros,
piso 16, techo 64 y margen 16 por borde.
Las 12 observaciones.
[Pesos y biblioteca](../2026-11-22-banco-piper/README.md).

| Reposo solicitado | Primer PCM corto, medio y largo (ms) |
| ---: | --- |
| 0 s | 48,53 / 50,68 / 65,26 |
| 1 s | 95,29 / 97,49 / 106,80 |
| 10 s | 82,16 / 58,76 / 113,84 |
| 60 s | 57,46 / 100,07 / 96,29 |

Todas las esperas llegaron a su duración pedida y cada largo mantuvo la misma
cantidad de muestras a 22.050 Hz. Hubo más demora en varias corridas con reposo.
Fue un piloto de una observación por celda, en orden creciente y con otros procesos
de desarrollo en la misma máquina. Queda repetir en Debian, alternar el orden,
medir percentiles y costo energético si se compara con una inferencia periódica
de calentamiento. La salida medida fue PCM en memoria.

```sh
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example banco_piper -- "$biblioteca_absoluta" "$json_sin_ruido" \
  "$codificador" "$decodificador" 1 --perfil 2,2,16,64,16 --reposo-segundos 60
```

El argumento admite enteros de 1 a 60. Para repetir el control sin reposo,
omitirlo. El costo de espera por corrida es tres veces el reposo por cada
repetición pedida, más calentamiento y síntesis.

## Segunda tanda en Debian x86-64

VM 201, ONNX Runtime 1.31.1 y Rust 1.100.0, con el ejemplo en `2c08772`.
Se usaron dos hilos, primer tramo 16, piso 32, techo 128 y margen 16.
Se reutilizaron los grafos de Daniela High y el JSON con ambos ruidos
en cero. Ocho procesos en orden 0, 1, 10, 60, 60, 10, 1 y 0 segundos.
Cada proceso aportó una observación por largo después de calentar.
La VM ejecutó los bancos de esta tanda en serie.

| Reposo | Mediana del primer PCM corto | Medio | Largo |
| ---: | ---: | ---: | ---: |
| 0 s | 105,18 ms | 115,66 ms | 151,19 ms |
| 1 s | 103,36 ms | 112,85 ms | 146,10 ms |
| 10 s | 102,34 ms | 113,65 ms | 147,57 ms |
| 60 s | 101,86 ms | 111,84 ms | 146,06 ms |

Las 24 observaciones mantuvieron el recuento de muestras por largo a
22.050 Hz. Se verificó que cada espera alcanzó el tiempo pedido.
Con este perfil, la mediana tras 60 s de silencio quedó a menos de
6 ms de la mediana sin espera en los tres largos. Dos observaciones
por celda resultan insuficientes para estimar p99. Falta medir en
hardware real y comparar energía antes de decidir sobre un latido de
calentamiento. f12.044 permanece parcial.
Observaciones.
Identidad de las entradas.

Para reproducir el ensayo anterior en Debian, usar el mismo comando,
sustituir el perfil por `2,16,32,128,16` y respetar el orden indicado.
El target privado se limpió al terminar. Los CSV separados por proceso
y el registro de limpieza están en
`/home/blindtext/blindtext-1123-reposo.XvGWjylc` en la VM.
