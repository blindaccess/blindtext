# Primer cuadro audible con Mateo

Fecha: 3 de diciembre de 2026. VM 201, Debian 13 en x86-64, CPU i5-1240P y
PipeWire 1.6.11 con sumidero nulo. Binario de BlindText compilado en release
sobre el árbol verificado. RHVoice se construyó desde el tag 1.18.5 con su
módulo de español y Mateo. Daniela usó los modelos Daniela High y ONNX
Runtime 1.31.1 instalados en la VM.

El banco sintético publicó 20 cambios de foco por serie, con dos semillas
por motor y una separación de 1000 a 1120 ms. Contó el tiempo desde que el
lector recibió el evento hasta el primer cuadro audible en el callback
de PipeWire. El diagnóstico confirmó qué motor habló en cada serie.
Estos tiempos corresponden al grafo de prueba.

- eSpeak, serie 1. Mediana 12,97 ms, p95 20,91 ms y p99 22,96 ms.
- eSpeak, serie 2. Mediana 11,10 ms, p95 18,77 ms y p99 24,52 ms.
- Mateo, serie 1. Mediana 20,95 ms, p95 24,83 ms y p99 24,94 ms.
- Mateo, serie 2. Mediana 14,50 ms, p95 23,44 ms y p99 23,53 ms.
- Daniela, serie 1. Mediana 18,72 ms, p95 85,74 ms y p99 97,46 ms.
- Daniela, serie 2. Mediana 19,66 ms, p95 91,70 ms y p99 131,82 ms.

Mateo y eSpeak registraron cero faltas de PCM y cero callbacks tardíos.
Daniela registró 41 y 40 faltas de PCM, respectivamente, y cero callbacks
tardíos. Los primeros cuadros se pudieron identificar en las seis series.
En el cierre de la segunda serie de eSpeak, el lanzador comprobó el archivo
antes de que el proveedor escribiera su última línea. La traza guardada
contiene los 20 eventos y `fin: eventos=20`; se procesó después con el mismo
diagnóstico.

Con un directorio de datos vacío, el diagnóstico registró eSpeak y el aviso
«RHVoice con Mateo no está disponible». La prueba nativa confirmó PCM audible,
corte y síntesis posterior con Mateo instalado. La misma prueba pasó con el
binario genérico bajo el modelo Core 2 Duo de QEMU. La notebook física
seguía inaccesible por red durante estas corridas.

Percentiles y defectos de audio.
