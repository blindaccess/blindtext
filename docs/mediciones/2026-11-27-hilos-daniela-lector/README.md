# Cantidad de hilos de Daniela en el lector

Se midió el lector con Daniela High y ONNX Runtime 1.31.1 en la
VM 201, Debian 13, cuatro vCPU e i5-1240P. El diagnóstico compilado
de `2aa608a` expuso `--hilos-daniela` con la misma validación del
lector. Cada entorno recorrió 1, 2, 3, 4, 4, 3, 2 y 1 hilos
con focos GTK cada 1800 ms. El segundo entorno añadió un proceso
`yes` a la misma prioridad en la VM. Ambos usaron un sumidero
PipeWire privado.

Los 132 focos rotulados del análisis tuvieron primer callback
atribuible y se conservaron todas las marcas. Las 16 capturas
del sumidero tuvieron señal y registraron su resumen de cierre.
La latencia va desde el evento recibido hasta la primera muestra
con señal en el callback. Se seleccionaron los focos «Aceptar,
botón», «Cancelar, botón» y «texto». Los p95 por serie, con
7 a 9 muestras, equivalen al máximo observado en la serie.

| Hilos | p95 sin carga (ms) | p95 con carga (ms) | CPU del lector con carga (s por serie) |
| ---: | ---: | ---: | ---: |
| 1 | 147,45–509,19 | 434,42–778,13 | 11,72–13,08 |
| 2 | 90,24–98,72 | 300,66–382,25 | 27,33–27,41 |
| 3 | 96,80–102,90 | 383,74–466,87 | 44,53–45,08 |
| 4 | 104,94–344,93 | 1218,30–1229,42 | 56,08–56,58 |

Se conservan dos hilos para el perfil de referencia. Con carga,
tres hilos redujeron el p50 a 99,23–101,29 ms frente a
117,15–119,24 ms con dos. Los dos hilos dieron el menor extremo
de latencia en ambos entornos y usaron aproximadamente 17 s menos
de CPU que los tres hilos por serie bajo carga. Las subcorridas
con dos y tres hilos fueron 413 y 410 en conjunto bajo carga.
Queda por ajustar para la PC de uso habitual si su perfil difiere.

El guion tomó la muestra final de CPU antes de cerrar el lector;
en el guion general se intenta obtenerla después de esperar la
salida del proceso. La ventana de CPU fue de 18,2–19,1 s y se
midió con ticks de usuario y sistema. Las cifras del callback
no miden la latencia acústica de un parlante.

Sin carga, con carga,
sumidero, [guion](medir.sh),
[análisis](resumir.py) y trazas.
Los bloques completos se conservaron en
`/home/blindtext/blindtext-1127-hilos-lector.Np6I63Pi`.
