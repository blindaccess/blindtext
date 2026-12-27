# Precalentar el espejo cuando se crea una ventana

GTK3 puede emitir `Window.Create` antes de que la ventana se active o
reciba un foco. Ese intervalo permite preparar la ficha de la ventana y
sus ancestros con el lote asíncrono que ya usa la activación.

El lazo conserva la última creación de la tanda. Si la misma ventana se
destruye en esa tanda, descarta la creación. Una activación de ventana
tiene prioridad y un foco en curso conserva su lote. La creación usa el
precalentado disponible sin cambiar el foco de lectura ni pedir voz.

Para revertir la decisión, quitar la candidatura por `Window.Create`.
Las señales de caché y el precalentado al activarse la ventana siguen
atendiendo las altas y los focos.
