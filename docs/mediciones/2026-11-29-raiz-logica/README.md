# Nivel de una raíz con hijos lógicos

Este banco usó Debian, una aplicación que habla
AT-SPI en un bus privado y un sumidero de audio nulo.
La raíz publica `PadreLogicoDe` con la referencia
de un hijo y omite `HijoLogicoDe`. El lector dice
«nivel 1» después de identificarla.

El banco también prueba un objeto con dos padres
posibles y un hijo declarado, y una raíz con una
lista de padres vacía y un hijo declarado. Ninguno
recibe nivel. Una relación de hijo con una referencia
al propio objeto o nula tampoco sirve para reconocer
una raíz.

En `cancelacion-logica` la aplicación emite el nuevo
foco al recibir la consulta del primer ancestro.
La respuesta se retiene 160 ms. El lector registra un
lote cancelado y el foco siguiente se anuncia sin un
nivel del objeto anterior.

Para reproducir, usar el mismo banco y opciones del
[anuncio por padres](../2026-11-29-nivel-logico/README.md)
con `--escenario raiz-logica`,
`--escenario raiz-logica-incompleta` o
`--escenario cancelacion-logica`.

Anuncios del banco.
Eventos y contador de cancelación.
