# Nivel en árboles lógicos en el segundo anuncio de foco

El banco ejecuta Blindtext en Debian con un bus
AT-SPI privado y audio en un sumidero nulo. La
aplicación publica una hoja, una rama y una raíz.
En el árbol físico los tres tienen el mismo
contenedor. El nivel solo se conoce mediante dos
relaciones `HijoLogicoDe`. Al enfocar la hoja por
primera vez, `Cache.GetItems` no ha entregado ni
la rama ni la raíz.

La hoja sale en el primer anuncio y «nivel 3» sale
en una continuación de la misma causa. Con una ruta
ausente, un ciclo o varios padres se conserva el
anuncio sin nivel. El escenario de cancelación
difiere 160 ms la respuesta del primer ancestro
y publica el foco siguiente antes de que la
aplicación envíe la respuesta. No aparece un nivel
tardío.

El recorrido hace como máximo una solicitud al bus
por vez. Conserva hasta 16 nodos en memoria fija,
falla ante una referencia inválida y comparte el
plazo existente de 50 ms del segundo tiempo. Al
cambiar el foco se cancela el pedido y se descarta
su resultado.

## Repetición

Desde la raíz de las fuentes en Debian, con
`binario` y `salida` en rutas de la sesión.

```sh
for modo in nivel-logico referencia-ausente ciclo-logico ambiguo-logico cancelacion-logica; do
  flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
    scripts/banco-sintetico.sh --salida "$salida/$modo" \
    --binario "$binario" --escenario "$modo" --eventos 2 \
    --pausa-ms 1000 --jitter-ms 0
done
```

Anuncios del banco.
Eventos de cancelación.
