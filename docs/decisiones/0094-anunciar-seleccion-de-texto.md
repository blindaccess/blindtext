# 0094: anunciar los cambios de selección de texto

GTK4 publica el cambio de cursor al ampliar o reducir la selección con
Mayúsculas y flechas. En la sonda de GtkTextView, la señal de selección llegó
al quitarla. Por eso BlindText atiende ambas entradas. Drena el teclado
antes de consultar el movimiento del cursor, incluso si la señal de texto
llegó en la misma vuelta.

En un objeto de texto enfocado, `GetNSelections` distingue la selección vacía
de un error. `GetSelection(0)` obtiene el rango de una selección contigua.
El lector compara los rangos para decir cuánto se agregó o se retiró.
Un fragmento agregado de hasta 64 caracteres se lee con `GetText`.
Las selecciones largas o con varios fragmentos se resumen. Al reducir la
selección se anuncia la cantidad retirada sin volver a leer ese intervalo,
porque una edición puede haber cambiado su contenido.

Las consultas son asíncronas y se cancelan al sustituirlas o perder el
foco. Las contraseñas quedan excluidas antes de pedir texto y antes de
anunciarlo. La selección de un documento repartida entre varios objetos
corresponde a f19.005. Desde el 2026-12-25, la que abarca varios párrafos de
un editor o de una página también se lee, objeto por objeto
([decisión 0133](0133-what-the-strict-audit-changed.md)).
[Interfaz de texto AT-SPI](../../interfaces/atspi/Text.xml).
