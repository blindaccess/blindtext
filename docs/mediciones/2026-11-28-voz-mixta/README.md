# Voz mixta en GTK y PipeWire

Debian 13 en la VM 201, fuentes `1e81222f`. El lector
se inició en una sesión GNOME privada con `--voz mixta`,
eSpeak, Daniela High y ONNX Runtime 1.31.1. El comando
«Decir todo» tuvo 36 segundos antes del corte del guion.
La bitácora contiene las primeras 25 líneas consecutivas
del fixture, una vez cada una. Después se recorrieron los
anuncios de navegación y se cerró el lector. Se observaron
un hilo dueño de eSpeak y los hilos de Piper. Se perdieron cero
marcas. La captura del sumidero contiene 2.531.328 cuadros
estéreo con señal finita.

La bitácora cuenta órdenes admitidas. El callback de PipeWire
no tenía prioridad de tiempo real y el diagnóstico registró
321 subcorridas y 22 callbacks tardíos en esa sesión. La
prueba comprueba el recorrido de las dos voces, con huecos
de audio en la VM. La evidencia acústica se limita al monitor del sumidero.

La prueba nativa con ambos motores registró los inicios
1, 2, 4 y 5. La orden 3 produjo un fallo recuperable.
Las órdenes 1 y 5 tuvieron marcas de eSpeak. El consumidor
usó avisos del trabajador. Tras cortar la orden neuronal 6
en otro hilo, se descartó la orden pendiente 7 y solo empezó
la 8 de eSpeak, con 27.727 muestras. Con la ruta de ONNX
ausente, la sesión GTK anunció el respaldo y el motor
efectivo fue eSpeak.

Prueba nativa.
Diagnóstico GTK.
Pasos del conductor.
Aviso de respaldo.

Para repetir la corrida, usar `scripts/medir-texto.sh --voz mixta
--comando hablar-foco --modo atajos --intervalo-ms 850` en Debian.
En una copia del conductor, esperar 36 segundos después de
`decir-todo`. Indicar las rutas de ONNX Runtime y la voz al binario
si difieren de las rutas de instalación. La captura completa
queda en `/home/blindtext/blindtext-1128-mixta.NIJxOPXL`.
