# Decir todo con un enlace inverso

El banco usa el lector y el atajo de Decir todo en
Debian. El proveedor aislado publica tres controles
hermanos con texto por AT-SPI. A carece de enlace
hacia adelante. B declara `FlujoDesde` hacia A en
el caso positivo o hacia C en el control negativo.

El lector lee A y B una sola vez en el primer caso.
En el control negativo termina al acabar A. El
texto de C queda fuera de ambas lecturas. La prueba
usa los focos posteriores solo para cerrar el
diagnóstico y obtener su bitácora.

El enlace directo conserva prioridad. Con una
respuesta válida sin enlace directo, la consulta
inversa solo considera al hermano inmediato que
conoce el espejo, con padre e índice vigentes. El
enlace debe coincidir en nombre de bus y ruta. Se
vuelve a comprobar la posición antes de continuar.
El recorrido no descubre enlaces inversos entre
objetos que no sean hermanos contiguos conocidos.

## Repetición en Debian

```sh
for caso in 0 1; do
  BLINDTEXT_FLUJO_SIN_ORIGEN=$caso flock -o "$HOME/verificar.cerrojo" \
    nice -n19 ionice -c3 scripts/medir-texto.sh --salida "$salida-$caso" \
    --comando hablar-foco --modo flujo-inverso --intervalo-ms 17000 \
    --binario "$binario" --tecla-lector insert --voz espeak
done
```

Anuncios del banco y del control negativo.
