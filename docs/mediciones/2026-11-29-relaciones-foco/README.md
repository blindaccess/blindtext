# Etiqueta, descripción y error relacionados del foco

La revisión `d4191c98` se probó en Debian 13, VM 201.
Se mantuvo el primer anuncio a partir del espejo. Las
respuestas de relaciones y del nombre de sus destinos
entran por el segundo tiempo.

En el bus privado, la aplicación de prueba publicó
tres focos durante tres vueltas. El primero tenía
nombre vacío y relación con «Etiqueta del banco».
El segundo tenía nombre propio y descripción por
relación. El tercero estaba inválido y apuntaba a
«Error relacionado del banco». Se verificaron tres
anuncios de cada fuente y cero marcas perdidas.

En GTK4, «Guardar cambios, botón» salió antes de
«Se guardarán los cambios pendientes». La entrada
«Archivo» produjo «editable, valor inválido, El
archivo no puede estar vacío». GTK también publicó
«Nombre del archivo» como nombre propio derivado
de su etiqueta. El banco sintético cubrió el caso
en que la propiedad conserva el nombre vacío.

La tanda inicial de foco común dio medianas de
32,40 ms para la referencia y 33,04 ms para el
candidato preliminar. El máximo candidato de
539,69 ms corresponde a una sola observación y
queda visible en el resumen. La medida externa
usa un sumidero nulo y la siguiente señal
observada, con el ruido de sincronización de una VM.

## Repetición

Con `binario` en la ruta del lector compilado y
`salida` en un directorio privado de la VM, ejecutar
desde la raíz del repositorio.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  scripts/banco-sintetico.sh --salida "$salida/banco" \
  --binario "$binario" --escenario relaciones --eventos 9 \
  --pausa-ms 1000 --jitter-ms 0
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  scripts/medir-externo-foco.sh --sujeto blindtext --escenario foco \
  --eventos 8 --intervalo-ms 2300 --binario "$binario" --salida "$salida/gtk" \
  --aplicacion "ESCENARIO=relaciones INTERVALO_MS=2300 python3 scripts/prueba-aplicacion-gtk.py 4 17"
```

Anuncios del banco ·
Anuncios de GTK ·
Resumen temprano de foco.

En la revisión exacta, 30 muestras por serie válida
dieron medianas de 31,76 ms en la referencia y
32,50 ms en el candidato. Los percentiles 95 fueron
42,84 y 42,46 ms. Los máximos fueron 43,05 y 43,03 ms.
El diagnóstico GTK se ejecutó por separado porque el
conductor de extremo a extremo no produjo su archivo
de anuncios en esa sesión.
Resumen exacto de foco.
