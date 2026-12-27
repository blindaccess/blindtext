# Anuncio de la vista general de GNOME

En Debian 13, con GNOME Shell 48.7, eSpeak y un sumidero nulo de PipeWire,
el lector anunció «Vista general. Buscar.» al abrir con Super. Al escribir
la primera letra, anunció «Buscar, texto». Al cerrar con Escape y volver a
pulsar Super, repitió el anuncio de apertura. Al navegar al resultado de
Configuración, el nombre accesible que publicó el shell fue «Settings»
en la sesión de prueba.

Se usó el teclado virtual de Mutter en una sesión aislada con una ventana
GTK4. El recorrido fue Super, T, flecha abajo, Escape, Escape, Super y Escape.
`blindtext diagnostico hablar-foco` registró las frases y las marcas del
lector. `scripts/grabador-sumidero.py` capturó 49 tramos audibles.

- Primera apertura. «Vista general. Buscar.» en 16,033 ms.
- Foco de búsqueda. «Buscar, texto» en 12,941 ms.
- Segunda apertura. «Vista general. Buscar.» en 20,212 ms.

Cada cifra va desde la recepción del evento AT-SPI hasta el primer cuadro
audible de la misma causa. Son tres observaciones en la VM. La sesión se
ejecutó sin `XDG_CURRENT_DESKTOP` para comprobar que el nombre accesible
de la raíz de la aplicación basta para identificar GNOME Shell.
