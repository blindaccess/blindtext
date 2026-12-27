# Activación preparada en «Dónde estoy»

El proveedor AT-SPI aislado de Debian publicó un control armado
(Confirmar), otro armado y presionado (Aplicar) y uno sin esos estados
(Cancelar). KWin recibió tres pulsaciones de Insert+Tab. El lector
anunció «acción lista para activar» una sola vez, para Confirmar.
La traza del trabajador registró el primer PCM de ese anuncio.

El banco se ejecuta desde la raíz con un binario de Debian en
`target/debug/blindtext` y una ruta temporal para la salida.

```sh
scripts/audio-nulo.sh -- /usr/bin/python3 -B \
  docs/mediciones/2026-12-02-activacion-preparada/banco.py "$salida"
```

Traza de frases y PCM.
Evidencia Linux.
