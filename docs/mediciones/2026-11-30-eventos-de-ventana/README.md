# Eventos de ventana en GTK3 y Chromium

## Creación

En GNOME Wayland, `Window.Create` de una ventana GTK3 precedió a
`Window.Activate`. La base consultó la ruta después de la activación.
Con f18.028, el monitor registró `GetRole`, `GetState` y otros pedidos
de la ficha entre las dos señales.

La variante emergente emitió `Window.Create` y mantuvo el foco en el
botón de A. Se consultó la ficha de B, que quedó inactiva y en silencio.
Registro del bus, el foco y los dichos.

El banco usa `creacion-sin-foco.py` y `sonda-creacion.py` en el entorno
GNOME de `scripts/medir-texto.sh`. `ATSPI_DISABLE_P2P=1` hace visibles
las consultas en el bus compartido. Indicar la ruta de captura con
`BLINDTEXT_SONDA_METODOS` y usar `BLINDTEXT_VENTANA_TIPO_POPUP=1` para
la variante emergente. La sonda registra en un mismo reloj las señales
de ventana y las llamadas de `Accessible` y `Properties`.

## Activación y desactivación

En Debian con GNOME Wayland, GTK3 emitió `Deactivate A`, `Activate B`,
`Deactivate B` y `Activate A` en ese orden. Mientras B estaba activa,
el botón de A cambió de nombre y GTK3 emitió `PropertyChange`. El lector
quedó en silencio durante ese cambio. Al regresar a A, leyó la ventana
y el botón con su nombre nuevo.

La prueba repitió el recorrido con un control enfocable en B y con el
foco de B deshabilitado. En el segundo caso el lector anunció B por su
activación, aunque GTK3 tenía B activa sin un control enfocado. Cada
activación efectiva produjo un solo anuncio de ventana. Los cambios
rápidos del marco del compositor quedan cubiertos por la regla de
relevo de 150 ms y las pruebas de `olvida_anuncio`.
Señales, foco y PCM.

Para repetir la medición, usar el entorno GNOME de `scripts/medir-texto.sh`
con `retorno.py` y `sonda-retorno.py`. Ejecutar una vez con el botón de
B enfocable y otra con `BLINDTEXT_VENTANA_B_SIN_FOCO=1`. Si Wayland no
concede el regreso pedido por GTK, enviar Alt+Escape con el teclado
virtual para volver a A. Mantener los archivos `.pasos`, `.valores`,
`.dichos` y `.tramos` y pasar ambos prefijos a `comprobar-retorno.py`.

## Destrucción

Al cerrar Ventana B, GTK3 emitió Window.Destroy con su ruta. La prueba
defunct_marca_el_objeto_destruido del espejo aplica ese tipo de señal y
comprueba que el objeto queda destruido. La política de cola conserva el
evento y le asigna prioridad máxima. Registro.

## Maximizar, restaurar y renombrar

GDK confirmó el paso a maximizada y el regreso al tamaño normal. La
sonda tenía suscripciones a `Window.Maximize` y `Window.Restore` y no
recibió esas señales. El cambio de título llegó por
`Object.PropertyChange`, y el cierre por `Window.Destroy`. La corrida
tampoco confirmó un estado minimizado en GDK. GTK3 dejó abiertas estas señales para otros proveedores. Registro GTK3.

Para repetir la secuencia se usan `estados.py` y `sonda-estados.py`
en una sesión GNOME Wayland aislada, con la sonda antes de abrir GTK3.

## Minimizar y restaurar en Chromium

Chromium 156.0.8078.114 emitió `Window.Minimize` y
`Window.Restore` desde la misma ventana. DevTools confirmó los
estados normal, minimizada y normal. El cambio de título volvió a
llegar como `Object.PropertyChange:accessible-name`.
Registro de Chromium.

BlindText suscribe las dos señales y aplica el estado minimizado
al objeto emisor en orden de llegada. Los avisos repetidos del
mismo tipo y ventana se agrupan con prioridad máxima. Minimizar
cancela el aviso pendiente de esa ventana. Restaurar limpia el
estado minimizado. La activación y el foco se siguen por las
señales de su propio recorrido.

Chromium y las ocho compuertas de Debian acreditan f18.024 y f18.026.
Evidencia Linux.

La segunda corrida confirmó la transición real
de normal a maximizada y el cierre de B con A aún abierta. Chromium no
emitió `Window.Maximize` ni `Window.Close` para esas operaciones.
Para repetir, usar [sonda-estados-chromium.py](sonda-estados-chromium.py)
dentro de un bus de sesión privado con Mutter headless ya iniciado y
`WAYLAND_DISPLAY` apuntando al socket de esa sesión. Chromium usa un
perfil temporal y DevTools por tuberías.

En la Mac aprobaron ocho compuertas y 1.395 pruebas. Siete pruebas
y la compuerta de latencia requieren Linux.
