# Daniela en el lector y el monitor de PipeWire

Debian x86-64 en la VM, con las fuentes del lector en `2c08772` y
los cambios de instrumentación que llegaron a 1.02.42. Se compilaron
dos binarios de laboratorio. Ambos usaron dos hilos intra-op para
Daniela, techo de 128 cuadros y margen de 16. Se variaron solo el primer
tramo y el piso. El piso de ambas variantes fue de 32 cuadros.

## Corte

Cuatro procesos en orden 16/32, 24/32, 24/32, 16/32. Cada uno recibió
12 teclas de corte separadas por 1,2 s. Se emparejaron las marcas de
inyección y llegada con un residuo máximo de 10 ms respecto del desfase
mediano. La primera serie con 24/32 quedó fuera de la comparación por
una llegada 68,176 ms fuera de la alineación de las demás. Fue la
décima tecla, causa 14. Desde la llegada hasta el primer callback de
corte transcurrieron 12,874 ms. Se conserva su traza. Las otras series
tuvieron un emparejamiento único y cero marcas perdidas.

| Serie | Inicio interno de botón p50 | Huecos de al menos 100 ms | Subcorridas de salida |
| --- | ---: | ---: | ---: |
| 16/32, primera | 163,164 ms | 0/22 ventanas | 42 |
| 24/32, segunda | 207,416 ms | 0/22 ventanas | 4 |
| 16/32, segunda | 178,489 ms | 0/22 ventanas | 56 |

24/32 volvió a reducir las subcorridas y retrasó el primer cuadro de
los anuncios de botón respecto de las dos series válidas de 16/32.
El máximo observado de inicio del anuncio estuvo entre 602 y 862 ms
en las tres series. El contador de subcorridas y los silencios largos
miden fenómenos distintos. En esta tanda quedaron tres procesos
comparables. Sigue pendiente una segunda observación válida de 24/32
con orden alternado. Un intento posterior omitió la ruta explícita a
ONNX Runtime y se detuvo al arranque con el error de ciclo de eSpeak
de la revisión anterior al arreglo. El perfil del lector permanece en
evaluación.

Los huecos se buscaron en los tramos del monitor. Cada hueco tenía que
caer dentro de una ventana delimitada por el primer callback y el
siguiente corte, con 10 ms de margen respecto de ambos extremos.
La mediana de inicio de botón usa las etapas internas de llegada de
foco y primer callback. Resumen por proceso.

Para volver a alinear los tres procesos aceptados desde este directorio:

```sh
python3 -B ../2026-11-23-corte-y-eco-daniela/f12-040-auditar-marcas.py \
  --escenario corte series/corte-daniela-16-1 series/corte-daniela-24-2 series/corte-daniela-16-2 \
  > /tmp/blindtext-corte-alternado.json
```

Las capturas originales y la huella de ambos binarios están en
`/home/blindtext/blindtext-1123-alternado.Ma3aiX8y` en la VM.
Se retiraron los dos binarios y el target de compilación.
Huella de los binarios.
[Medición independiente de foco](../2026-11-23-foco-externo-daniela/README.md).
