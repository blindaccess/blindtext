# 0089: anuncio de la apertura de la vista general de GNOME

Actualiza la decisión 0070. GNOME Shell 48.7 publica el cambio de
visibilidad de `Overview` al pulsar Super. El buscador puede recibir
el foco recién al escribir y presentarse como texto editable sin nombre.
La etiqueta del toolkit declara `clutter` en esa sesión.

El lector reconoce el panel por su rol, su nombre accesible en inglés o
español y el nombre de la raíz del mismo emisor AT-SPI. Usa el espejo
para identificarlo y no inicia consultas de D-Bus en ese recorrido.
Cuando el panel aparece, dice «Vista general. Buscar.». Reserva «Buscar»
como nombre del campo editable sin etiqueta dentro del panel. El foco del
marco y los paneles anónimos del shell se consideran transiciones internas.
En GNOME Shell 48.7, uno de esos paneles recibe foco al iniciar y declara
los estados enfocable y enfocado. La regla también se aplica en ese caso.
Los paneles con nombre y los paneles de otras aplicaciones conservan
su presentación ordinaria.

El ocultamiento vuelve a habilitar el anuncio para la siguiente apertura.
La prueba usó el teclado virtual de Mutter y eSpeak en Debian 13, con
el entorno `XDG_CURRENT_DESKTOP` ausente.

[Recorrido y medición](../mediciones/2026-12-03-vista-general-gnome/README.md).
