# Hilos intraoperador y formato en Daniela High

Ocho procesos consecutivos en Mac ARM64, Rust 1.100.0 en release y ONNX Runtime 1.31.1.
Se midieron seis observaciones por combinación y largo de frase, con dos procesos de
tres repeticiones. Cada proceso descartó la primera pasada de cada largo. El perfil fijó
primero en 2 cuadros, piso en 16, techo en 64 y margen en 16 por borde. El receptor
recibió PCM en memoria. Las 72 observaciones y el orden de ejecución.

| Formato e hilos | Primer PCM corto, medio y largo (medianas, ms) | Factor de tiempo real corto, medio y largo (medianas) |
| --- | ---: | ---: |
| ONNX, 1 | 88,27 / 89,89 / 109,08 | 1,24 / 1,37 / 1,42 |
| ONNX, 2 | 52,28 / 54,59 / 68,38 | 0,60 / 0,75 / 0,53 |
| ONNX, 4 | 37,67 / 40,34 / 54,48 | 0,42 / 0,34 / 0,30 |
| ORT, 2 | 56,66 / 57,61 / 72,72 | 0,67 / 0,83 / 0,61 |

Cuatro hilos dieron la menor mediana ONNX en los tres largos. Se conservó una ejecución
larga de 8,46 s con cuatro hilos y factor de tiempo real 1,97. No se aisló su causa.
Los grafos conservaron el ruido de la voz, con diferencias de duración entre
observaciones. La variante ORT cambia a la vez el grafo optimizado y la configuración de
carga y desactiva el preempaquetado. La medición empieza después de cargar los modelos.
Los resultados orientan la repetición en Debian con varias series y control de carga.
El banco conserva el perfil predeterminado.
Preparación y carga en ORT.

```sh
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example banco_piper -- "$biblioteca_absoluta" "$json" "$codificador" "$decodificador" \
  3 --perfil 2,2,16,64,16
```

Los pesos ONNX y la biblioteca son los de la medición anterior. Para ORT, el
codificador tiene SHA-256 `2d20b93dfcee8a644ece1a4d9f635097ceb7a29136932f2dc69b5b427ecc7564` y el
decodificador `8a8524c9bfc3e65bb529dd1d8d0e5d45f9f8d947c10def1e3452c7de5455766b`.
[Pesos y biblioteca de referencia](README.md).
