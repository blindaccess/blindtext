# Eco de Daniela con clips del paquete

Debian 13, VM 201, ONNX Runtime 1.31.1, Daniela High y
fuentes `6bb4bb8b`. El mismo binario se probó en el orden
base, paquete, paquete y base. En cada sesión privada se
escribieron 12 letras, una cada 83 ms, con eco confirmado
y captura del monitor de PipeWire.

| Modo | Primeros callbacks | Antes de la siguiente tecla | p50 por serie |
| --- | ---: | ---: | ---: |
| Síntesis bajo demanda | 5/24 | 3/22 | 72,66 y 79,29 ms |
| Paquete de clips | 24/24 | 22/22 | 14,89 y 13,71 ms |

La ventana de plazo termina al llegar la siguiente tecla al
lector. Las últimas teclas de cada serie quedan fuera del
denominador. En la base, el p50 describe los callbacks
observados. Las cuatro series alinearon las llegadas con
un residuo menor de 10 ms y tuvieron cero marcas perdidas.
El p95 con clips fue de 25,52 y 24,32 ms. La prueba mide el
inicio de cada eco, con audio capturado en un sumidero privado.

La sonda de PCM obtuvo del trabajador las 6.144 muestras de
«a» y las 7.168 de «b», iguales por bits a sus clips.
Cortó una segunda «a» tras retirar su primera muestra y
comprobó que «b» conservaba su propio inicio de orden y
su PCM íntegro. La orden sin clave en el paquete produjo
13.568 muestras mediante la síntesis normal.

Resumen, alineación,
trazas, [sonda](sonda.rs) y [guion](medir.sh).
Para repetir el resumen, dar a `resumir.py` la carpeta de
trazas y el `f12-040-auditar-marcas.py` del banco anterior.

Las capturas completas están en `/home/blindtext/blindtext-1127-clips-final.AhSetKtu` de la VM.

Con un proceso concurrente de carga, el paquete produjo 18
primeros callbacks en dos series y ninguno llegó antes de
la siguiente tecla. La base tuvo un callback tardío entre
las series que se pudieron alinear.
[Medición con carga](carga/README.md).
