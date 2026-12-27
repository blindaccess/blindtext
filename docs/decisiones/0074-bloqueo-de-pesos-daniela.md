# 0074. Bloqueo optativo de los pesos de Daniela

El lector y `diagnostico hablar-foco` admiten
`--bloquear-pesos-daniela` con voz Daniela o mixta.
La preparación carga ambos grafos como regiones de solo
lectura y los fija con `mlock`. Los dueños de esas regiones
viven hasta el cierre de sus sesiones ONNX. El paquete de
clips conserva su política de memoria. La carga normal
sigue siendo la opción predeterminada.

Si el kernel rechaza el bloqueo, se descarta el arranque
de Daniela, se libera cualquier región ya bloqueada y se
anuncia el respaldo a eSpeak. En voz mixta se conserva el
eSpeak que ya se preparó.

El bloqueo cubre las regiones de los archivos de los grafos.
Cualquier copia interna de ONNX Runtime queda fuera. El
proceso necesita un límite de memoria bloqueada suficiente.
La prueba de Debian observó 111.908 KiB en el trabajador
durante la síntesis con un límite de 128 MiB. Los límites
del servicio y del sistema quedan a cargo del entorno donde
se instala el lector.

[Prueba en Debian](../mediciones/2026-11-28-bloqueo-daniela/README.md).
