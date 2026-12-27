# Aviso de carga del documento en foco

En Debian, un proveedor de ensayo emitió señales AT-SPI en un bus
privado mientras el lector hablaba con eSpeak y PipeWire nulo.

- El final de carga del documento que contiene el foco anunció el
  título disponible una vez, incluso al repetir la señal.
- El documento en segundo plano y el final tardío de una carga
  cancelada quedaron fuera del aviso.
- Una recarga habilitó otro aviso. Mientras el título anterior estaba
  pendiente de consulta, el lector dijo «Documento cargado».

El aviso se encola detrás del foco. Un cambio de foco usa el corte
habitual del lector. El banco se ejecuta en Linux con
`scripts/audio-nulo.sh -- python3 -B`, la ruta de `banco.py` y
`--binario` apuntando al lector compilado.

- [Banco](banco.py)
- Anuncios y señales
- Evidencia de Debian
