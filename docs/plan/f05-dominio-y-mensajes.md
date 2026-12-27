# f05: dominio y mensajes

objetivo: tener el vocabulario propio del lector, puro y probado, sin ninguna tecnología.

crates: `dominio`, `mensajes`, `aplicacion`.

depende de: f00.

terminado cuando: las reglas puras tienen pruebas unitarias y de propiedades, y la prueba de arquitectura confirma que no dependen de nada externo.

cantidad de puntos: 33.

## puntos

- f05.001: definir `Rol` como enum propio con todos los roles de la referencia 04.
- f05.002: definir `Estado` y `ConjuntoEstados` sobre 64 bits.
- f05.003: definir `Relacion`.
- f05.004: definir `IdObjeto` como identificador compacto.
- f05.005: definir `ObjetoAccesible` con lo que necesita la presentación.
- f05.006: definir `Atributos` como pares prestados.
- f05.007: definir `Foco`, `VentanaActiva` y `AplicacionActiva`.
- f05.008: definir `UnidadTexto`: carácter, palabra, oración, línea y párrafo.
- f05.009: definir `RangoTexto` y `PosicionCursor`.
- f05.010: definir `SegmentoPresentacion`: texto, sonido, pausa, cambio de voz.
- f05.011: definir `Prioridad`: interrumpir, encolar, reemplazar, baja.
- f05.012: definir `Cortesia` para regiones vivas: apagada, cortés, asertiva.
- f05.013: definir `Modo`: foco, navegación, revisión plana, aprendizaje, paso directo, dormido.
- f05.014: definir `ComandoLector` con todos los comandos de la fase f32.
- f05.015: definir `Verbosidad`, `NivelPuntuacion`, `EstiloMayusculas` y `EstiloNumeros`.
- f05.016: definir `Perfil`.
- f05.017: definir `Idioma`.
- f05.018: definir errores del dominio con `thiserror`.
- f05.019: escribir la regla pura de ancestros nuevos: comparar foco anterior y actual.
- f05.020: escribir la regla pura de filtrado del estado seleccionado según selección sigue a foco.
- f05.021: escribir la regla pura de posición: `tres de diez`.
- f05.022: escribir la regla pura de niveles en árboles.
- f05.023: escribir la regla pura de repetición de caracteres.
- f05.024: escribir la regla pura de orden de presentación.
- f05.025: crear el crate `mensajes` con secciones por módulo.
- f05.026: poner cada texto de la referencia 04 en `mensajes`.
- f05.027: preparar `mensajes` para más idiomas, con español primero.
- f05.028: definir los puertos de `aplicacion` listados en `docs/arquitectura.md`.
- f05.029: escribir los casos de uso iniciales: `PresentarCambioDeFoco`, `PresentarCambioDeVentana`, `CortarVoz`.
- f05.030: crear dobles de prueba para cada puerto.
- f05.031: probar los casos de uso con esos dobles.
- f05.032: cerrar la fase con `cargo fmt --check`, clippy, pruebas y prueba de arquitectura.
- f05.033: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
