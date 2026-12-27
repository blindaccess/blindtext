# Eco de eSpeak con inferencia concurrente de Daniela

Debian 13 y VM 201, lector 1.02.45, eSpeak y ONNX Runtime 1.31.1.
Se enviaron 12 teclas cada 83 ms por serie. El orden fue control,
carga, carga y control. En las series de carga, el banco de Daniela
corrió sus grafos en un proceso aparte con dos hilos y un receptor
en memoria. El proceso del banco estuvo activo a ambos lados de
cada corrida del lector. Los contadores registraron 42,19 y 42,02 s
de CPU en esos intervalos.

- eSpeak solo. 22/22 ecos antes de la siguiente tecla. Los p50
  por serie fueron 13,904 y 13,352 ms. Los p95 fueron 24,407
  y 24,144 ms.
- eSpeak con el banco activo. 22/22 ecos antes de la siguiente
  tecla. Los p50 fueron 15,929 y 15,058 ms. Los p95 fueron
  24,223 y 25,244 ms.

Las cuatro series marcaron las 12 llegadas, 12 confirmaciones,
12 órdenes y 12 callbacks. Se miden marcas internas del lector.
La prueba confirma el eco bajo competencia por CPU en la VM. Aún
falta medir el modo mixto con un dueño de eSpeak y una sola salida
en el mismo proceso, con lectura larga y corte reales.

[Guion](medir.sh).
[Auditor de las marcas](../2026-11-23-corte-y-eco-daniela/f12-040-auditar-marcas.py).
Los registros completos quedan en
`/home/blindtext/blindtext-1127-eco-con-onnx.rvv7UdlG`.
Se limpió el target del ensayo y se cerraron los bancos auxiliares.
