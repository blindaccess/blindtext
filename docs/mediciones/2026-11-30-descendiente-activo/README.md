# Descendiente activo de una tabla GTK3

## Comprobación de f18.009

En Debian con GTK3, Blindtext leyó la primera, segunda y tercera fila,
y volvió a leer la primera al regresar. Cada paso dejó PCM de eSpeak.
El proveedor aislado volvió a leer sus dos hijos y el contenedor al
recibir la referencia nula. Los tres casos negativos quedaron en silencio.
Cadenas de padres, dichos y PCM.

Al salir de la primera celda, el espejo ya registraba la pérdida de
foco de esa celda. Su padre seguía siendo la tabla, y la tabla conservaba
el foco tanto en `GetState` como en el espejo. En el proveedor aislado,
el espejo ya registraba el foco del contenedor al anunciar el primer
descendiente. Eso autorizaba los relevos siguientes incluso con los
hijos sin foco. El filtro ahora considera el foco del contenedor al
comprobar la cadena vigente del objeto de lectura.

Para repetirlo, usar el entorno GNOME de `scripts/medir-texto.sh` con
`descendiente.py` y `sonda-descendiente.py`. Para el proveedor, aplicar
`banco-descendiente.patch` con `git apply --unidiff-zero` en una copia del
repositorio. Ejecutar el escenario `descendiente-activo` en un bus de accesibilidad
privado, con tres objetos iniciales y una pausa de 3400 ms. La sonda
usa `AT_SPI_BUS_ADDRESS` cuando está definida. Conservar `.dichos`,
`.tramos` y `.pasos` o `.proveedor` y ejecutar
`python3 comprobar.py PREFIJO_GTK3 PREFIJO_PROVEEDOR`.

## Reproducción inicial

El banco abrió un `Gtk.TreeView` en una sesión GNOME Wayland aislada de
Debian. Usó `set_cursor` para pasar por las filas primera, segunda,
tercera y primera. La tabla sostuvo el foco de teclado durante toda la
secuencia.

GTK3 emitió `Object.ActiveDescendantChanged` desde la tabla.
`detail1` fue el índice de fila desde uno. La variante contenía un
par `(so)` con el nombre del bus de la aplicación y la ruta de la celda.
Al cambiar de fila también se vieron los eventos de pérdida y alta
de `StateChanged:focused` sobre las celdas.

El lector registró la primera fila. La segunda y la tercera no
aparecieron en el registro de voz. Este banco documenta el evento
real y la conducta inicial para f18.009, que sigue abierto.

La [aplicación GTK3](descendiente.py) y la [sonda del bus](sonda-descendiente.py)
se ejecutaron dentro del entorno de `scripts/medir-texto.sh`. La sonda
se abrió antes de la aplicación. El teclado virtual activó la ventana
y cerró el lector al terminar la secuencia. Los
registros conservan los pasos, las señales y las frases.

## Primer intento de corrección

El proveedor de D-Bus confirmó dos hijos, retorno por
referencia nula y silencio para otro emisor, bus ajeno y pérdida de foco.
La repetición con GTK3 volvió a omitir las filas
segunda y tercera. Ese resultado llevó a comparar la cadena de padres
y el estado del contenedor al pasar de la primera celda a la segunda.
