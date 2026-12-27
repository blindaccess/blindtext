# Decir todo con eSpeak y Daniela en GTK

En Debian 13 se compiló `2205227` y se abrió el fixture de texto
del lector en una sesión GNOME privada. El conductor usó solo el
atajo de Decir todo, esperó 11 segundos y pidió cerrar el lector.
Se hicieron dos corridas y se verificó el hilo de voz esperado
en cada proceso.

El registro de ambos lectores contiene 11 líneas consecutivas,
en el orden del fixture y sin duplicados. Ambas corridas
saltaron la línea vacía y terminaron con «Lector cerrado.».
La comparación usa la bitácora de anuncios admitidos. Las
pruebas focales de 1.02.50 verificaron además los eventos de
primer PCM y de fallo bajo contrapresión, con callback simulado.

Órdenes eSpeak, órdenes Daniela,
hilos eSpeak, hilos Daniela.

Copia privada en `/home/blindtext/blindtext-1127-decir-todo-gtk.EisZBDs5` en la VM, con target limpio.
