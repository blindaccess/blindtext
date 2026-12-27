# Caché de frases cortas de Daniela

Se ensayó la revisión de referencia `9b041eec` y la
caché de `07b0ea63` en Debian 13, VM 201, con
ONNX Runtime 1.31.1, Daniela High con su configuración
original y dos hilos de inferencia. Se usó un target
privado por compilación de referencia y candidato.

El motor sintetizó «Ventana abierta.», «Menú
principal.» y «Tres elementos.». Repitió las tres
frases cuatro veces en el mismo proceso. El reloj
parte al pedir la frase y termina con el primer PCM
copiado del anillo. La sonda usa el despertar de
consumidor del lector. La latencia aquí corresponde al
PCM en memoria.

- Tono 100. Primer PCM mediano de 82,956 ms en
  la referencia y de 0,067 ms en las repeticiones
  con caché.
- Tono 125. Primer PCM mediano de 108,608 ms en
  la referencia y de 0,030 ms con caché.
- Con caché las 24 repeticiones son idénticas a la
  primera síntesis del texto correspondiente. Cada
  anuncio conserva un identificador nuevo. La
  referencia volvió a sintetizar las 24 repeticiones
  y produjo PCM distinto.

Tras cortar una orden larga iniciada, la repetición
entregó la última orden con el PCM almacenado y
marcador vigente, en ambos tonos. El primer PCM
tras el corte tardó 281,243 ms a tono 100 y 0,100 ms
a tono 125. Una sola medición por ajuste confirma
el descarte y la identidad. Queda medir la espera de
una inferencia en curso mientras el trabajador tiene
PCM nuevo disponible en caché.

## Repetición

Crear dos copias privadas en las revisiones indicadas,
con `sonda-cache.rs` en
`crates/infraestructura_voz/examples/blindtext-sonda-cache.rs`
de cada copia. El guion espera las dos carpetas junto
a él y que la VM ya tenga el paquete, la voz y ORT en
sus rutas. Correr desde el directorio común.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  bash medir-cache.sh cache-base
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  bash medir-cache.sh cache-candidato espera-cache
python3 -B resumir-cache.py cache-base.log cache-candidato.log
```

Cada orden usa un target separado por copia. Limpiar
con `cargo clean --target-dir` indicando el directorio
de cada copia al terminar.

Referencia · Candidato ·
Resumen.

## Foco con salida por PipeWire

El diagnóstico de foco corrió en GTK4 con la misma
voz y un sumidero nulo. El analizador obtuvo 14
mediciones válidas por serie, con Daniela activa y
cero marcas perdidas. La mediana cruda bajó de
103,81 a 32,60 ms. Se descartó un foco con audio en
curso en la serie con caché. Se conservó una serie
por variante, con el recorrido repetido de GTK.
Resumen del analizador.
