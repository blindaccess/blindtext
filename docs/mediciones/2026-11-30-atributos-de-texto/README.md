# Cambios de formato de texto en AT-SPI

En Debian, un `GtkTextView` real de GTK3 y otro de GTK4 mantuvieron el
foco durante cuatro operaciones. Se aplicó y quitó negrita y cursiva.
La sonda registró `object:text-attributes-changed` en el registro AT-SPI
y recibió otras señales de objeto. Ninguno de los dos proveedores
emitió `TextAttributesChanged` para las operaciones probadas.
Pasos y suscripciones.

Writer 25.2 también aplicó y quitó ambos formatos sobre texto seleccionado.
El complemento GTK3 se ejecutó en un montaje privado, con `SAL_FORCE_ACCESSIBILITY=1`.
La sonda solo recibió eventos del compositor. La prueba confirma los cambios
de formato de Writer y deja pendiente observar su propio proveedor AT-SPI.
Origen de las señales de Writer.

Para repetir la prueba, usar la sesión GNOME de `scripts/medir-texto.sh`
con `atributos.py`, `sonda-atributos.py` y `BLINDTEXT_GTK_VERSION` en 3
o 4 según la versión de GTK a medir.

Para Writer, `writer-atributos.py` necesita Python con UNO y un ejecutable
con soporte GTK3 en `BLINDTEXT_WRITER_BINARIO`. El guion crea un perfil
temporal y usa una tubería local para despachar los comandos de formato.

## Chromium 156 en Debian

Chromium 156.0.8078.114 publicó cuatro señales `TextAttributesChanged`
desde el mismo objeto del editor. Se aplicó negrita, se agregó cursiva,
se retiró negrita y se subió el tamaño. El proveedor informó el peso
`700`, el estilo `italic`, el retiro del peso y el paso de `12pt` a
`16pt`, siempre sobre el rango `0, 17)`.
[Señales y consultas.

Para repetirlo, servir chromium-atributos.html
por HTTP en loopback dentro de una sesión privada de Mutter. Arrancar,
en ese orden, `sonda-atributos.py` y Chromium con
`--ozone-platform=wayland --force-renderer-accessibility=complete`.
La sonda puede consultar el formato de cada señal con `--consultar`.
El editor envía al servidor una marca de carga y otra por cambio.

BlindText pide la señal al registro. La tanda agrupa los cambios
repetidos de un mismo objeto con prioridad normal. El diagnóstico del
espejo cuenta estos cambios en `atributos_texto` y la ficha accesible
conserva sus propios atributos. El anuncio del formato corresponde a
f19.013 y f19.014. Chromium y las ocho compuertas de Debian acreditan
f18.021. Evidencia Linux.

En la Mac aprobaron ocho compuertas y 1.393 pruebas. Siete pruebas
y la compuerta de latencia requieren Linux.
