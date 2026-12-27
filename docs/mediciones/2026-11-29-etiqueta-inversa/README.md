# Marcador nulo y etiqueta que apunta al foco

El lector prueba dos controles en Debian con un bus
AT-SPI privado. El primero carece de nombre propio
y de `EtiquetadoPor`. La etiqueta inmediatamente
anterior está en el espejo y publica `EtiquetaDe`
hacia ese control. El lector usa el nombre de la
etiqueta para completar el anuncio. Una segunda
corrida cambia el destino de la etiqueta por otro
control y comprueba que ese nombre queda fuera.

El nombre propio y `EtiquetadoPor` tienen prioridad.
La consulta individual usa el plazo de 50 ms de
las relaciones y se cancela al cambiar de foco.
La búsqueda solo considera una etiqueta contigua
con posición vigente en el espejo.

La prueba Linux
`relacion_nula_con_destino_se_ignora_y_el_paquete_continua`
construye una respuesta binaria `GetRelationSet` con
un marcador nulo, una relación de etiqueta y un
código desconocido. Comprueba que el espejo conserva
estas dos últimas entradas y omite el marcador nulo.

## Repetición en Debian

```sh
for caso in 0 1; do
  BLINDTEXT_ETIQUETA_OTRO=$caso flock -o "$HOME/verificar.cerrojo" \
    nice -n19 ionice -c3 scripts/banco-sintetico.sh --salida "$salida-$caso" \
    --binario "$binario" --escenario etiqueta-inversa --eventos 2 \
    --pausa-ms 1000 --jitter-ms 0
done
```

Anuncios del banco y del control negativo.
