# Espera activa por inferencia de Daniela en Debian

El banco de 1.02.43 se ejecutó en la VM 201 con ONNX Runtime 1.31.1,
dos hilos intra-op, primer tramo 16, piso 32, techo 128 y margen 16.
Ambos ruidos del JSON se fijaron en cero. Se hicieron ocho procesos
en orden global, dedicado, dedicado con corte, global sin espera y
la secuencia inversa. Cada proceso registró dos observaciones por largo
después de calentar los mismos grafos.

El modo dedicado con corte configura
`session.force_spinning_stop=1` en codificador y decodificador.
La espera se permite durante cada inferencia. ONNX Runtime solicita
detenerla al salir de Run. El modo global sin espera la desactiva desde
la creación del entorno. El receptor de la sonda recibe PCM en memoria.

| Política | CPU p50 tras 0–200 ms | CPU p50 tras 200–1000 ms | Primer PCM p50 corto, medio, largo |
| --- | ---: | ---: | ---: |
| Global predeterminada | 200 ms | 320 ms | 103,170 / 112,432 / 148,504 ms |
| Dedicada predeterminada | 200 ms | 320 ms | 156,297 / 158,460 / 191,642 ms |
| Dedicada con corte | 0 ticks | 0 ticks | 104,437 / 114,299 / 148,039 ms |
| Global sin espera | 0 ticks | 0 ticks | 102,789 / 113,455 / 145,715 ms |

El reloj de CPU resolvió intervalos de 10 ms. La sesión dedicada con
corte mantuvo el segundo posterior a las 12 frases por debajo de esa
resolución en ambas ventanas. Compartió el orden de magnitud de primer
PCM de los dos modos globales. Los cuatro modos entregaron 8448, 28.672
y 92.928 muestras según el largo. La política con corte opera al terminar
cada inferencia, un límite más fino que el final de una frase o de su
reproducción. Más abajo se contrasta ese cambio con foco, corte y eco del lector.

[Medición anterior en el lector](../2026-11-23-espera-activa-linux/README.md).
Identidad de los insumos.

## Repetición

Aplicar primero la sonda de reposo
y después el parche del pool a una copia privada
de `4f775b1`, usando `git apply --unidiff-zero`. El
[guion de la tanda](medir.sh) espera la copia en el subdirectorio
`repo` y registra una pareja de CSV y contadores de CPU por proceso.
El directorio de la VM fue
`/home/blindtext/blindtext-1126-espera-dedicada.y5eH3RHB`.
Se limpió su target.

## Confirmación en el lector

Se usó un único binario de laboratorio de 1.02.43, con un selector
de pool para ambas sesiones. En modo dedicado se activó explícitamente
`session.intra_op.allow_spinning=1` junto con
`session.force_spinning_stop=1`. El binario confirmó el pool efectivo
en cada serie. El orden fue global, dedicado con corte, dedicado con
corte y global, con ocho focos por serie.

Hubo 16 inicios válidos y cotejados con PCM en cada condición.
El p50 global fue 82,791 ms y el dedicado, 81,269 ms. Los p95 fueron
99,614 y 126,913 ms. Con 16 muestras, ese p95 es el valor máximo.
La prueba corrió con la VM limitada a dos CPU y asignada a los
núcleos de rendimiento del host. La política se conserva en
laboratorio. La medición energética en la PC de uso queda pendiente.

Medición por foco.
[Guion del lector](medir-lector.sh).
Los PCM originales están en
`/home/blindtext/blindtext-1126-espera-lector.WG2vhjon`.
Se limpió el target de la sonda.

## Corte y eco del lector

En la VM 201 se repitió la prueba con el mismo selector. Se
hicieron dos corridas por política de corte y dos de eco rápido
en orden alternado. Las ocho se alinearon con la inyección.

- Corte. Se obtuvieron 24/24 callbacks por política. Con el pool
  global, los p50 por serie fueron 14,72 y 16,72 ms. Con el
  dedicado y corte al salir de Run fueron 10,66 y 7,69 ms.
  Los p95 por serie estuvieron entre 17,95 y 20,88 ms.
- Eco cada 83 ms. Cumplieron el plazo 3/22 con el global y
  4/22 con el dedicado. Daniela sigue perdiendo ecos a ese ritmo.

Se acredita el ensayo f12.024. La espera activa está habilitada
durante Run y se corta al salir de cada inferencia del pool
dedicado. En el banco quedó por debajo del contador de CPU
durante el segundo posterior a la frase. En el lector se midieron
foco, corte y eco. El selector se conserva como sonda de laboratorio
y la decisión de configuración queda para la PC de uso.

Resultados de corte y eco.
[Guion del lector](medir-corte-eco.sh).
Capturas completas en `/home/blindtext/blindtext-1127-espera-corte-eco.7k63OKYJ`.
Se limpió el target.
