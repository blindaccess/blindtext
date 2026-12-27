# f20: navegación general

objetivo: moverse por todo sin depender del foco. acá está el hito 3.

crates: `aplicacion`, `dominio`.

depende de: f11, f19.

terminado cuando: dónde estoy, decir todo, revisión plana, navegador de objetos y tablas funcionan con voz neuronal en gtk y qt.

cantidad de puntos: 40.

## puntos

- f20.001: implementar dónde estoy básico y detallado.
- f20.002: leer barra de estado.
- f20.003: leer título de ventana.
- f20.004: leer botón por defecto.
- f20.005: leer tamaño y posición.
- f20.006: leer selección actual.
- f20.007: leer enlace actual.
- f20.008: implementar decir todo con avance por oración.
- f20.009: mantener decir todo al cruzar objetos con `FLOWS_TO`.
- f20.010: permitir adelantar y atrasar durante decir todo.
- f20.011: implementar el modelo de revisión plana con `Text.GetBoundedRanges` y `Component.GetExtents`.
- f20.012: armar líneas por coordenadas de ventana.
- f20.013: recorrer por línea, palabra y carácter.
- f20.014: mantener el punto de revisión independiente del foco.
- f20.015: unir revisión y foco en los dos sentidos.
- f20.016: copiar y anexar lo revisado.
- f20.017: buscar dentro de la revisión.
- f20.018: implementar el navegador de objetos, arriba, abajo, siguiente y anterior.
- f20.019: simplificar el árbol en el navegador de objetos.
- f20.020: activar el objeto navegado.
- f20.021: implementar navegación de tablas.
- f20.022: leer encabezados de fila y columna.
- f20.023: permitir fijar encabezados dinámicos.
- f20.024: leer celdas combinadas.
- f20.025: leer filas enteras según preferencia.
- f20.026: implementar lista de acciones.
- f20.027: implementar notificaciones con historial.
- f20.028: mostrar lista de notificaciones.
- f20.029: implementar información del sistema: hora, fecha, batería, cpu y memoria.
- f20.030: implementar portapapeles: leer contenido.
- f20.031: resolver lectura del portapapeles en wayland, como gpaste en gnome y klipper en kde.
- f20.032: implementar aviso de modificadores activos.
- f20.033: implementar barras de progreso por voz y sonido.
- f20.034: implementar mensajes emergentes y toasts sin cortar lo que se estaba diciendo.
- f20.035: respetar `Object.Announcement` con su cortesía.
- f20.036: presentar conmutador de aplicaciones de gnome y kde.
- f20.037: marcar el hito 3.
- f20.038: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## puntos agregados el 2026-11-03

salen de las críticas de usuarios a orca, ver `docs/revisiones/2026-11-03-criticas-orca-claude.md`. van antes del punto de cierre de la fase, aunque su número sea mayor.

- f20.039: armar la revisión plana desde el espejo local de f06, con las cajas de `Component.GetExtents` guardadas y mantenidas por `BoundsChanged`, sin recorrer el árbol por d-bus al moverse; consultar solo lo marcado como desactualizado.
- f20.040: medir la revisión plana palabra por palabra en una página larga de firefox y en gtk, contra orca con la misma versión anotada, y guardar el número en `docs/mediciones/`. en orca esa lectura demora uno o dos segundos por recorrer el árbol entero (orca-list, 2021).
