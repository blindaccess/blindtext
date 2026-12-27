# Tab en un diálogo GTK3 con Daniela

En la VM Debian 201 se abrieron dos sesiones GNOME
aisladas con GTK 3.24.49 y PipeWire 1.4.2. Se usó el
binario de diagnóstico de `e9a476ae`, ONNX Runtime 1.31.1
y Daniela High con ruido en cero. Se registraron 12 Tab
separados por 2,2 segundos por serie. Los anuncios
identificaron el diálogo, recorrieron del botón 2 al
12 y volvieron al botón 1. El lector confirmó Daniela
en ambas series y reportó cero marcas perdidas.

| Tono | Tab con señal | Mediana tecla a señal | Máximo |
| ---: | ---: | ---: | ---: |
| 100 | 12 de 12 | 85,34 ms | 115,93 ms |
| 125 | 12 de 12 | 111,31 ms | 179,35 ms |

El PCM del monitor tuvo F0 de 181,20 Hz a tono 100
y 228,91 Hz a tono 125. Es una estimación acústica
sobre las ventanas periódicas de la captura completa.

La latencia usa el monitor del sumidero nulo. Estas
series pequeñas agregan el recorrido de Tab a la
evidencia de f12.040. Quedan los demás escenarios de
f01, muestras para estimar percentiles y la repetición
con salida física.

## Repetición

En una copia privada de `e9a476ae`, aplicar `dialogo.patch`
con `git apply --unidiff-zero`. Preparar el binario
`target/debug/blindtext` y apuntar `voz` a un directorio
privado con los grafos de Daniela y un JSON con
`inference.noise_scale` y `inference.noise_w` en cero.
`ort` apunta al archivo de ONNX Runtime y `salida` a un
directorio existente. Desde la copia privada, en Debian,
ejecutar para cada tono.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  scripts/medir-externo-foco.sh --sujeto blindtext \
  --binario "$PWD/target/debug/blindtext" --escenario tab \
  --salida "$salida/tab-$tono" --eventos 12 --intervalo-teclas-ms 2200 \
  --aplicacion "python3 -B scripts/aplicacion-toolkit.py gtk3 dialogo 39" \
  --opciones "--voz daniela --onnxruntime $ort --voces $voz --tono-daniela $tono"
python3 -B scripts/analizar-medicion-externa.py --escenario tab --json \
  "tono-$tono=$salida/tab-$tono"
```

El monitor entrega f32le estéreo a 48.000 Hz. Para
repetir la estimación de F0, convertir ambas capturas
a mono a 22.050 Hz y usar el analizador del ensayo de
tono.

```sh
for tono in 100 125; do
  ffmpeg -v error -f f32le -ar 48000 -ac 2 -i "$salida/tab-$tono.pcm" \
    -ac 1 -ar 22050 -f f32le "$salida/mono-$tono.f32le"
done
python3 comparar_frecuencia.py "$salida"/mono-{100,125}.f32le
```

[Analizador](../2026-11-28-tono-daniela/comparar_frecuencia.py) ·
Frecuencias medidas ·
Anuncios a 100 ·
Anuncios a 125 ·
Entorno.
