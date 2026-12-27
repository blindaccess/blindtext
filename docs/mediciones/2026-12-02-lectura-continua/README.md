# Decir todo con texto seleccionable y animaciones

El lector y un proveedor AT-SPI de ensayo se ejecutaron en Debian.
Se usaron seis sesiones de D-Bus, cada una aislada, y eSpeak con un
sumidero PipeWire nulo.

- El texto seleccionable de solo lectura produjo las dos frases
  enlazadas. El control sin estado seleccionable produjo el informe
  del foco.
- Un campo de contraseña produjo el informe del foco. Si el campo
  aparecía como destino del flujo, la lectura terminó al llegar a él.
- Una animación sin interfaz Text entre dos tramos permitió leer
  ambos. En el control con el estado animado ausente, el proveedor
  terminó después del primer tramo.

El banco llama al comando del lector directamente después del primer
foco válido. Esta llamada evita RemoteDesktop de Mutter y conserva el
lazo, el servicio de texto y el motor de voz. El parche de medición se
aplica con `git apply --unidiff-zero` a una copia descartable del commit
`f370d074`. Después de
compilar el binario, se ejecuta el banco con `scripts/audio-nulo.sh`
y `python3 -B`, pasando la ruta del binario mediante `--binario`.

- [Banco D-Bus](banco.py)
- Parche de medición
- Frases registradas
