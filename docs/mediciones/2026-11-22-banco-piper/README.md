# Primer PCM y factor de tiempo real de Daniela High

La revisión `2876c43b1f1a9375fa7ca92d14e1bfde25f99516` se midió en Mac ARM64 con Rust
1.100.0, perfil release y ONNX Runtime 1.31.1. El banco retuvo el pool compartido de dos
hilos intra-op, procesó tres longitudes y descartó una pasada de cada perfil. Cada
configuración se ejecutó en su propio proceso con una repetición registrada por perfil.
Los números salen del mismo programa y los tamaños de ambos ensayos constan en el
CSV de observaciones.

El primer tiempo empieza con la codificación del texto fonético y termina al recibir el
primer PCM en memoria. El total termina al agotarse el flujo. El receptor simula el consumo
de la cola con el reloj. El factor de tiempo real es el tiempo total dividido por la duración
del PCM. Un valor menor que uno indica que el cálculo terminó antes que la duración generada.

- Primer tramo 2, piso 4, techo 16 y margen 16. Primer PCM de 50,26 a 66,06 ms. Factor de
  tiempo real de 1,57 a 2,29.
- Primer tramo y margen iguales, piso 16 y techo 64. Primer PCM de 51,12 a 66,92 ms.
  Factor de tiempo real de 0,50 a 0,73.

El segundo proceso cambió solo `PISO_TRAMOS` y `TECHO_TRAMOS` en una instantánea temporal.
Los modelos conservaron el ruido de la configuración oficial y produjeron distintos números
de muestras. La serie sirve para elegir configuraciones que comparar en Linux. Quedan la
latencia nativa, las repeticiones para percentiles y la reproducción por el lector.

## Repetir

```sh
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example banco_piper -- "$biblioteca_absoluta" "$voz/es_AR-daniela-high.onnx.json" \
  "$voz/transmision/es_AR-daniela-high.encoder.onnx" \
  "$voz/transmision/es_AR-daniela-high.decoder.onnx" 1
```

La biblioteca dinámica del ensayo tiene SHA-256 `f8b06155feece624e55e49124340eea279da812529ae6fbc46a9f2be9c9cad2e`.
Los modelos tienen los hashes registrados para Daniela. [Preparación y procedencia](../../entorno/instalar-daniela.md).

[Serie posterior de hilos intraoperador y grafos ORT](hilos-y-formato.md).
