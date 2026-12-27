# Duración de Daniela sobre el flujo por tramos

Debian 13, VM 201, Daniela High con ruido en cero, ONNX
Runtime 1.31.1 y Rubber Band 3.3.0. Las pruebas usaron
dos hilos de inferencia.

## Llegada de los tramos

El banco de `42ff08f6` guardó 18 órdenes, con tres
frases, factores de modelo 1× y 3× y tres pasadas.
Los tiempos se tomaron antes de copiar el PCM. Se
escribieron los archivos al terminar cada orden.

La reproducción pasó los tramos a R2 con los tiempos
de llegada grabados. Estimó el primer bloque de 256
muestras sumando el costo del DSP al tiempo del tramo.
El resultado incluye el costo del guion. Usa el primer
bloque en memoria como extremo y excluye PipeWire.

- Corta. Primer PCM mediano de 52,54 ms y primer
  bloque procesado estimado a 53,03 ms.
- Media. Primer PCM mediano de 93,93 ms y primer
  bloque procesado estimado a 94,40 ms.
- Larga. Primer PCM mediano de 119,60 ms y primer
  bloque procesado estimado a 120,10 ms.

Las nueve órdenes de 3× entregaron su primer bloque
en el primer tramo. La salida recortada alcanzó la
duración estimada con el factor de cada frase. En la
primera orden de cada largo, la F0 estimada cambió
menos de 0,6 % en las frases media y larga. En «Sí.»
subió 7,6 % con solo cinco ventanas periódicas tras
comprimir.

## Motor del lector

La sonda usó el trabajador y el anillo de Daniela
con una frase sintetizada y el clip de «a» del
paquete. Cada combinación arrancó en un proceso nuevo.
Se registró el primer PCM y se repitieron la frase y
el clip tras cortar una orden larga iniciada.

- Tono, velocidad y duración a 100. Frase de 68.608
  muestras. Clip de 6.144, idéntico al paquete.
- Velocidad 300 y duración 100. Frase de 43.008
  muestras. Clip de 6.144.
- Velocidad 300 y duración 59. Frase de 25.344
  muestras. Clip de 3.584. Con tono 125 se mantuvo
  la misma longitud.
- Velocidad 50 y tono 80. La duración 150 aumentó
  la frase de 107.520 a 161.280 muestras y el clip
  de 6.144 a 9.216.

La frecuencia fue 22.050 Hz y todas las salidas
cumplieron el objetivo redondeado a cuadros de 256.
Los PCM de la frase y del clip, antes y después
del corte, coincidieron bit a bit en las seis
combinaciones. La F0 estimada de la frase rápida pasó
de 182,30 Hz a 183,59 Hz con duración 59, y a
228,50 Hz al añadir tono 125. Queda pendiente la
comparación de inteligibilidad para elegir f12.036.

## Repetición

Para registrar los tramos, aplicar `tramos.patch` en
una copia privada de `42ff08f6` con
`git apply --unidiff-zero`. Preparar `ort`, `json`,
`encoder` y `decoder` como en el
[banco de velocidades](../2026-11-28-velocidad-daniela/README.md).
Crear el directorio vacío de capturas y, en Debian,
ejecutar desde la copia privada. `target` apunta a un
directorio de compilación exclusivo de la medición.

```sh
export CARGO_TARGET_DIR="$target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export ORT_DISABLE_TELEMETRY=1 BANCO_PCM_DIR="$capturas"
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  cargo run --offline --locked --release -p infraestructura_voz --example banco_piper -- \
  "$ort" "$json" "$encoder" "$decoder" 3 --perfil 2,10,16,128,16 > decodificador.csv
```

Copiar el [guion de compresión](../2026-11-28-velocidad-daniela/medir-compresion.py)
junto a `medir-flujo.py`. Ejecutar ambos pasos en la
misma VM. El guion guarda los PCM comprimidos en un
directorio privado.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  python3 -B medir-flujo.py "$capturas" "$comprimidas" > flujo.csv
```

Para repetir el motor del lector, copiar `sonda-real.rs`
como `crates/infraestructura_voz/examples/blindtext-sonda-tempo.rs`
en una copia privada de `bcfa5556`. `paquete` apunta al
paquete de eco existente. Repetir con un proceso por
combinación de tono, velocidad y duración.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  cargo run --offline --locked --release -p infraestructura_voz --example blindtext-sonda-tempo -- \
  "$ort" "$json" "$encoder" "$decoder" "$paquete" "$pcm" 125 300 59
cargo clean --target-dir "$target"
```

Tiempos del flujo · Registro del motor ·
Frecuencia del motor · SHA-256 de las entradas.

En un recorrido adicional se pasaron los tres ajustes
por `diagnostico hablar-foco` con GTK4 y PipeWire.
El diagnóstico confirmó Daniela y cero marcas perdidas.
El analizador detectó señal en los nueve focos que
evaluó, con mediana de 118,82 ms de foco a señal en
sumidero nulo. Medición de foco.
