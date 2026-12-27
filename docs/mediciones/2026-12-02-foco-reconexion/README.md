# El foco durante la reconexión al bus AT-SPI

El banco levantó dos buses D-Bus privados. El lector inició con el primero
y reconectó al segundo después de cerrar el primero. El registro nuevo
demoró 800 ms su lista de aplicaciones y el proveedor emitió el primer
foco durante esa espera.

- Si el foco seguía vigente, el lector esperó a conocer su aplicación,
  comprobó el estado en el bus nuevo y lo dijo una vez.
- Si el foco se perdió mientras llegaba la lista, se descartó. El lector
  consultó y dijo el foco posterior.

- [Banco](proveedor.py)
- Traza de Debian

En la segunda versión el lote de foco reutiliza los estados que confirmó
el rescate para un objeto cuya ficha todavía falta. El mismo banco observó
una sola consulta `GetState` en el caso de foco conservado.
Traza actualizada.
