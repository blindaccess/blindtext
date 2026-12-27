# Corte de una decodificación de Daniela en curso

La prueba compara la caché de `07b0ea63` con la
revisión `b5c90c07`, que pide a ONNX que termine
la decodificación de la generación obsoleta. Se
usó la VM Debian 201, dos hilos, ORT 1.31.1 y los
ajustes de ruido originales de Daniela.

En cada proceso se almacena «Ventana abierta.».
Luego se sintetiza otra frase larga, se espera 30
u 80 ms a partir de su primer PCM y se corta. Se
pide inmediatamente la frase corta que estaba en
caché. Se mide desde el pedido de esa frase hasta
su primer PCM en el anillo. Hay tres observaciones
por espera y tono. En las 24 órdenes se verificó
la identidad nueva y las muestras completas del
anuncio en caché.

En tono neutro, la referencia tuvo medianas de
246,08 ms tras esperar 30 ms y 183,55 ms tras
esperar 80 ms. La revisión con corte activo tardó
2,08 y 2,31 ms, respectivamente. La medición usa el
PCM en memoria del lector. Queda medir el corte
durante la codificación y el tiempo audible con
salida física.

## Repetición

Preparar copias de las dos revisiones con
`sonda-corte-activo.rs` como
`crates/infraestructura_voz/examples/blindtext-sonda-corte-activo.rs`.
Dejar el guion junto a las carpetas. Las rutas de
ORT, del JSON original y del paquete se toman de
la instalación privada de la VM.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  bash medir-corte-activo.sh cache-candidato espera-cache
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  bash medir-corte-activo.sh corte-final-sonda espera-cache
python3 -B resumir-corte.py cache-candidato-corte.log corte-final-sonda-corte.log
```

Referencia ·
Corte activo · Resumen.
