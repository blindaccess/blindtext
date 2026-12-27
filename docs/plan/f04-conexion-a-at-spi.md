# f04: conexión a at-spi

objetivo: entrar al bus de accesibilidad, ver las aplicaciones y recibir eventos reales.

crates: `infraestructura_atspi`.

depende de: f03.

terminado cuando: `blindtext diagnostico eventos` imprime en texto cada evento de una sesión gnome wayland, y sobrevive al cierre de aplicaciones y a reinicios del bus.

cantidad de puntos: 31.

## puntos

- f04.001: leer `AT_SPI_BUS_ADDRESS` si existe.
- f04.002: llamar a `org.a11y.Bus.GetAddress` en el bus de sesión.
- f04.003: conectar al bus de accesibilidad.
- f04.004: leer `IsEnabled` y, si es falso en at-spi anterior a 2.61, escribirlo.
- f04.005: dejar activar gsettings `toolkit-accessibility` como opción para sistemas viejos.
- f04.006: poner `screen-reader-enabled` según la configuración de sesión.
- f04.007: leer el escritorio en `/org/a11y/atspi/accessible/root` del registro.
- f04.008: listar aplicaciones con `GetChildren`.
- f04.009: por cada aplicación leer `ToolkitName`, `ToolkitVersion`, `Version` y `AtspiVersion`.
- f04.010: detectar aplicaciones nuevas por `children-changed` en el escritorio.
- f04.011: detectar `Socket.Available`.
- f04.012: detectar aplicaciones que se fueron con `NameOwnerChanged`.
- f04.013: registrar `AddMatch` por cada interfaz de eventos.
- f04.014: llamar a `RegisterEvent` por cada evento de la lista inicial.
- f04.015: pedir en `RegisterEvent` las propiedades `accessible-name`, `accessible-role`, `accessible-description` y `accessible-parent`.
- f04.016: comprobar en gtk3, firefox, chromium y libreoffice que las propiedades llegan dentro del evento.
- f04.017: confirmar que gtk4 y qt no las mandan, y dejarlo en la tabla de particularidades.
- f04.018: decodificar la forma común `siiva{sv}`.
- f04.019: separar el sufijo `:system` de gecko.
- f04.020: unir remitente y ruta en una referencia interna sin consultar nada.
- f04.021: filtrar eventos de aplicaciones inactivas antes de decodificar el cuerpo.
- f04.022: descartar eventos viejos cuando llega uno más nuevo que los anula.
- f04.023: detectar aplicaciones que no responden y sacarlas del camino, como at-spi 2.60.1.
- f04.024: reconectar si el bus se reinicia, avisando con voz. (hecho sin voz; ver estado.md, el aviso hablado espera a f11)
- f04.025: llamar a `DeregisterEvent` al salir, sin depender de eso para quedar limpio.
- f04.026: crear el comando `blindtext diagnostico eventos`, con salida en líneas de texto y opción `--json`.
- f04.027: crear el comando `blindtext diagnostico arbol`, equivalente a `dump-tree.py` de orca.
- f04.028: crear el comando `blindtext diagnostico foco`, equivalente a `dump-focused-object.py`.
- f04.029: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f04.030: Registrar solo los eventos que tienen manejador en el modo vigente, y cambiar el registro al cambiar de modo: `mouse:*`, `bounds-changed`, `text-bounds-changed` y `visible-data-changed` se piden solo cuando una función los usa. Medir eventos por segundo antes y después en firefox y chromium.
- f04.031: Medir cuánto le cuesta el lector a cada aplicación: tiempo de la aplicación entre la tecla y el evento emitido, con el lector registrado y sin él. Es la etapa E0 de [latencia.md](latencia.md) y separa lo que el lector no puede mejorar (riesgo r03).
