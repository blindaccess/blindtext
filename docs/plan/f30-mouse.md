# f30: mouse

objetivo: oír lo que hay debajo del puntero y mover el puntero desde el lector.

crates: `infraestructura_wayland`, `aplicacion`.

depende de: f20.

terminado cuando: la revisión con mouse funciona en gnome y kde en wayland.

cantidad de puntos: 16.

## puntos

- f30.001: reutilizar el acceso de `org.freedesktop.a11y.Manager`.
- f30.002: llamar a `QueryPointer` y escuchar `PointerPositionChanged`.
- f30.003: volver a llamar tras cada señal, como pide el protocolo.
- f30.004: manejar el error `UnknownToplevel`.
- f30.005: resolver la ventana por `app-dbus-name` y `toplevel-object-path`.
- f30.006: resolver la ventana por `pid` en kwin.
- f30.007: buscar el objeto con `GetAccessibleAtPoint` en coordenadas de ventana.
- f30.008: presentar el objeto al quedar quieto el puntero.
- f30.009: no repetir el mismo objeto.
- f30.010: presentar palabra o línea debajo del puntero.
- f30.011: mover el puntero al objeto de revisión.
- f30.012: hacer clic izquierdo y derecho desde el lector.
- f30.013: resolver clics en wayland con portal o libei.
- f30.014: tratar pantallas múltiples.
- f30.015: probar en niri y cosmic.
- f30.016: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
