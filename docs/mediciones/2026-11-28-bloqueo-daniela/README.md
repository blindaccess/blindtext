# Bloqueo de pesos de Daniela en el trabajador

En la VM 201, Debian 13 y ONNX Runtime 1.31.1, se preparó
Daniela High con el constructor de voz que usa el lector.
La sonda leyó `VmLck` del proceso antes, durante la síntesis
y después de destruir el trabajador.

- Normal. 0 KiB bloqueados. Daniela produjo 51.200 muestras
  con señal.
- Límite de 8 MiB. El kernel rechazó `mlock`. El proceso
  volvió a 0 KiB bloqueados y eSpeak produjo 57.058 muestras
  con señal a través de la preparación recuperada.
- Límite de 64 MiB. El primer grafo cabía y los dos juntos
  superaban el límite. El rechazo dejó 0 KiB bloqueados.
  El respaldo de eSpeak también produjo señal.
- Límite de 128 MiB. Se observaron **111.908 KiB bloqueados**
  durante la síntesis, 49.920 muestras con señal y 0 KiB
  bloqueados tras cerrar el trabajador.

Se ajustó el límite solo para cada proceso y se quitaron los
privilegios antes de ejecutar la sonda. `VmLck` corresponde
al proceso completo. El código bloquea las regiones de los
archivos de los dos grafos. Las copias internas que pueda
hacer ONNX Runtime quedan fuera de esa garantía.

Para repetirlo, copiar [la sonda](sonda.rs) a
`crates/pruebas_extremo_a_extremo/examples/sonda_pesos_daniela.rs`
en una copia de las fuentes, construir el ejemplo y pasar
su ruta absoluta a [medir.sh](medir.sh) con las variables
`BLINDTEXT_ORT` y `BLINDTEXT_VOZ`.

## Lector y preferencia de arranque

Con `--voz daniela --bloquear-pesos-daniela`, el lector en
GTK dio el aviso de respaldo a 8 MiB y usó eSpeak. El máximo
de `VmLck` fue de 144 KiB. Con el límite de 128 MiB para el
lector, el motor efectivo fue Daniela y el máximo llegó a
112.052 KiB. La diferencia coincide con lo bloqueado por los
dos grafos en la sonda. El monitor capturó señal en los dos
casos y se perdieron cero marcas.

Resultados de la sonda.
Diagnóstico con respaldo.
Memoria con Daniela.

La revisión exacta `ab787b4f` se probó también con
`--voz mixta --bloquear-pesos-daniela`. El lector confirmó
el modo mixto, llegó a 112.052 KiB bloqueados y registró
cero marcas perdidas. Diagnóstico.
Memoria en modo mixto.
