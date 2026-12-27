# Caché de audio para anuncios breves de Daniela

Cada trabajador de Daniela conserva hasta cuatro
anuncios completos en orden de inserción. La clave
son los bytes exactos de la orden, hasta 96 bytes. El
modo de entrada, el modelo y los ajustes de voz son
fijos durante la vida de la caché.

Se conservan hasta 128 cuadros PCM de 256 muestras
por entrada. Con un búfer de captura reutilizable
se reservan 640 KiB de capacidad PCM al crear el
trabajador. El PCM almacenado ya pasó por el ajuste
de tono y duración. Un acierto vuelve a publicar por
el mismo anillo con la identidad y la generación de
la nueva orden.

La captura solo se incorpora si se completa la orden
y su generación sigue vigente. Un fallo, un corte o
una salida que supera la capacidad impiden guardarla.
Las solicitudes con clave de clip conservan el uso
del paquete o su síntesis de respaldo.

[Medición](../mediciones/2026-11-28-cache-daniela/README.md).
