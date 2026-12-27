# f35: sesión y arranque

objetivo: que el lector esté cuando el usuario lo necesite, desde la pantalla de inicio de sesión.

crates: `arranque`, `infraestructura_sistema`.

depende de: f20.

terminado cuando: al encender la máquina el lector habla en gdm y sigue dentro de la sesión, y se recupera solo de cualquier falla.

cantidad de puntos: 27.

## puntos

- f35.001: escribir `blindtext.service` con `Type=notify-reload`, `Restart=always` y `WatchdogSec`.
- f35.002: implementar `sd_notify` directo por socket, con `READY`, `WATCHDOG`, `RELOADING` y `STOPPING`.
- f35.003: poner `PartOf=graphical-session.target` y `After=graphical-session.target`.
- f35.004: poner `Wants=at-spi-dbus-bus.service`.
- f35.005: escribir la entrada de autoarranque con `AutostartCondition=GSettings org.gnome.desktop.a11y.applications screen-reader-enabled`.
- f35.006: responder al atajo del sistema para activar el lector.
- f35.007: integrar la opción de accesibilidad de gnome y kde que lanza el lector.
- f35.008: resolver convivencia con orca: detectar, avisar y no pelear.
- f35.009: instalar la voz para el usuario `gdm`.
- f35.010: hablar en la pantalla de inicio de sesión de gdm.
- f35.011: hablar en sddm.
- f35.012: hablar en greetd.
- f35.013: resolver el audio en la sesión de inicio y el paso a la del usuario.
- f35.014: mantener un solo lector al desbloquear.
- f35.015: recuperar la posición tras reiniciar.
- f35.016: guardar un registro de fallos sin datos privados.
- f35.017: probar suspender y volver.
- f35.018: probar cambio de usuario.
- f35.019: probar apagar y reiniciar con aviso.
- f35.020: medir arranque hasta primera palabra.
- f35.021: escribir `blindtext --replace`.
- f35.022: crear el servicio d-bus de control, equivalente a `org.gnome.Orca1.Service`.
- f35.023: exponer presentar mensaje, versión, salir y preferencias por ese servicio.
- f35.024: crear la interfaz por módulos para automatizar.
- f35.025: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f35.026: Medir el arranque por etapa con marcas (proceso iniciado, audio listo, voz lista, bus conectado, primera palabra) y poner una compuerta de 500 milisegundos; cargar con `dlopen` diferido lo que no hace falta para la primera palabra (onnx runtime, brlapi, liblouis).
- f35.027: Reinicio en caliente: tras un fallo, el proceso nuevo dice primero el foco actual; medir del fallo a la primera palabra.
