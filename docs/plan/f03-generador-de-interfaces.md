# f03: generador de interfaces

objetivo: producir código rust desde los xml oficiales, sin escribir firmas a mano.

crates: `generador_interfaces`, `infraestructura_atspi`.

depende de: f02.

terminado cuando: todas las interfaces de at-spi, `org.freedesktop.a11y`, portales y `org.freedesktop.Speech.Provider` están generadas, y regenerar no cambia nada.

cantidad de puntos: 23.

## puntos

- f03.001: copiar los xml de at-spi2-core 2.62.0 a `interfaces/atspi/` con nota de versión y licencia.
- f03.002: copiar `org.freedesktop.a11y.xml` a `interfaces/wayland/`.
- f03.003: copiar `org.freedesktop.portal.GlobalShortcuts.xml`, `InputCapture.xml` y `Realtime.xml` a `interfaces/portales/`.
- f03.004: copiar `org.freedesktop.RealtimeKit1.xml` a `interfaces/sistema/`.
- f03.005: copiar `org.freedesktop.Speech.Provider.xml` a `interfaces/voz/`.
- f03.006: escribir el lector de xml del generador.
- f03.007: generar una constante por interfaz, método, señal y propiedad.
- f03.008: generar una función por método que escriba el pedido en un búfer.
- f03.009: generar un decodificador tipado por respuesta.
- f03.010: generar un decodificador tipado por señal.
- f03.011: generar acceso a propiedades por `Properties.Get`.
- f03.012: mapear los tipos d-bus a tipos prestados de rust.
- f03.013: generar comentarios en español con la descripción de la referencia.
- f03.014: dejar el código generado en el repositorio para poder leerlo.
- f03.015: agregar una prueba que regenere y falle si hay diferencias.
- f03.016: aceptar las dos firmas de `Cache.GetItems`, la nueva y la vieja de qt.
- f03.017: aceptar la señal mal escrita `uUshade` sin depender de ella.
- f03.018: aceptar variantes con tipos inesperados sin fallar, descartando el dato.
- f03.019: generar la tabla de bits de estados y la conversión de los dos enteros de `GetState`.
- f03.020: generar el codificador de conjuntos de bits de `Collection`.
- f03.021: generar `RegisterEvent` con su lista de propiedades.
- f03.022: verificar las firmas generadas contra la introspección real de gtk4, qt, firefox y chromium.
- f03.023: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
