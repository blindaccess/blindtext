# Umbral de eSpeak en el lector

Se probó `13fda2f8` en la VM Debian 201 con GTK4 y
PipeWire en sesiones aisladas. Cada serie pidió una
velocidad nominal de Daniela de 300. En las series
que debían elegir eSpeak se indicó un archivo
inexistente de ONNX Runtime. El montaje eligió eSpeak
antes de cargar Daniela y prescindió del respaldo con
aviso.

- Voz Daniela, umbral 300. Habló Daniela, con mediana
  de 100,62 ms de foco a señal.
- Voz Daniela, umbral 299. Habló eSpeak, con mediana
  de 32,85 ms de foco a señal.
- Voz mixta, umbral 299. El diagnóstico confirmó
  eSpeak, con mediana de 35,41 ms.
- Voz eSpeak explícita, umbral 299. Habló eSpeak con
  sus ajustes habituales.

No hubo marcas perdidas en las cuatro series. La
duración de «Aceptar, botón» desde la primera hasta la
última señal bajó de 1.057,20 ms con eSpeak directo a
467,42 ms con el umbral. «Cancelar, botón» pasó de
1.044,83 a 443,07 ms. Las duraciones de ambas frases
en modo mixto con umbral quedaron a menos de 1 ms de
la serie que superó el umbral con voz Daniela.
Estos tiempos corresponden al monitor del sumidero
nulo y a un corpus chico.

## Repetición

`binario` es una compilación de la revisión indicada.
`ort` y `voz` son las rutas instaladas de ONNX Runtime
y Daniela. `salida` es el prefijo de la serie en un
directorio existente. Para la igualdad, usar Daniela,
umbral 300 y la biblioteca válida. Para probar la
conmutación, usar umbral 299 y `ort` inexistente.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  scripts/medir-externo-foco.sh --sujeto blindtext --binario "$binario" \
  --salida "$salida" --escenario foco --eventos 6 --intervalo-ms 1800 \
  --opciones "--voz $motor --velocidad-daniela 300 --umbral-espeak-daniela $umbral --onnxruntime $ort --voces $voz"
```

Analizar con `scripts/analizar-medicion-externa.py` y
`resumir-umbral.py`. El segundo guion delimita cada
anuncio por los focos de dos controles consecutivos de
la aplicación, y agrupa por nombre de botón.

Duraciones · Serie en igualdad ·
Serie sobre el umbral · Serie mixta ·
eSpeak directo.
