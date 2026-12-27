# f02: cable d-bus propio

objetivo: hablar d-bus directo por socket, sin copias en lectura y sin reservar memoria por mensaje.

crates: `infraestructura_dbus`.

depende de: f00.

terminado cuando: pasa pruebas de propiedades, fuzzing y diferencial contra `zbus`, y el banco muestra ganancia. si no la muestra, se aplica la compuerta de la decisión d03.

cantidad de puntos: 41.

## puntos

- f02.001: leer la especificación oficial de d-bus y anotar las reglas de alineación, en `docs/referencia/`.
- f02.002: definir tipos de firma y un validador que no reserve memoria.
- f02.003: implementar un lector de mensajes que devuelva vistas prestadas sobre el búfer de entrada.
- f02.004: soportar los dos órdenes de bytes en lectura.
- f02.005: implementar alineación por tipo en lectura y escritura.
- f02.006: implementar lectura de cadenas sin copiar, validando utf-8 solo cuando se usa el texto.
- f02.007: implementar lectura de variantes, estructuras, listas y diccionarios.
- f02.008: implementar salto rápido de valores que no interesan.
- f02.009: implementar el encabezado fijo y los campos: ruta, interfaz, miembro, nombre de error, serial de respuesta, destino, remitente, firma y descriptores.
- f02.010: implementar un escritor sobre un búfer preasignado.
- f02.011: implementar la autenticación `EXTERNAL` con el uid en hexadecimal.
- f02.012: negociar `NEGOTIATE_UNIX_FD`.
- f02.013: implementar conexión por socket unix con `SOCK_CLOEXEC` y modo no bloqueante.
- f02.014: interpretar direcciones d-bus: `unix:path=`, `unix:abstract=`, y las opciones `guid`.
- f02.015: recibir descriptores con `recvmsg` y `SCM_RIGHTS`.
- f02.016: manejar mensajes partidos entre lecturas.
- f02.017: poner un tope al tamaño de mensaje, porque todo lo que llega es no confiable.
- f02.018: implementar `Hello`, `AddMatch`, `RemoveMatch`, `RequestName`, `ReleaseName`, `GetNameOwner` y `NameHasOwner`.
- f02.019: implementar la señal `NameOwnerChanged`.
- f02.020: implementar `Properties.Get`, `Properties.GetAll` y `Properties.Set`.
- f02.021: implementar `Peer.Ping`, para diagnóstico.
- f02.022: implementar `Introspectable.Introspect`, para diagnóstico.
- f02.023: implementar pedidos en cadena sin esperar respuesta, con una tabla preasignada de serial a completador.
- f02.024: implementar plazo por pedido con `timerfd` compartido.
- f02.025: implementar cancelación explícita de un pedido.
- f02.026: implementar el lazo con `epoll`, `eventfd` y `timerfd`.
- f02.027: probar lectura y escritura con `proptest` de ida y vuelta para cada tipo.
- f02.028: correr `cargo-fuzz` sobre el lector durante al menos 24 horas.
- f02.029: comparar decodificación contra `zbus` en una prueba diferencial con mensajes reales grabados.
- f02.030: grabar mensajes reales de gtk4, firefox y chromium como casos de prueba.
- f02.031: probar contra `dbus-daemon` y contra `dbus-broker`.
- f02.032: medir viajes por segundo y latencia contra `zbus` con el mismo escenario.
- f02.033: medir costo de filtrar un evento descartado.
- f02.034: evaluar `io_uring` con recepción múltiple contra `epoll`, y adoptarlo solo si gana con claridad.
- f02.035: evaluar un hilo bloqueado en `recv` contra `epoll` para el socket principal.
- f02.036: decidir la compuerta d03 y anotar el resultado en `docs/decisiones.md`.
- f02.037: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f02.038: Medir con marcas el tiempo desde que el socket queda legible hasta que el evento filtrado sale del `hilo_bus`, percentiles 50 y 99, contra el objetivo E1 de [latencia.md](latencia.md).
- f02.039: Comprobar y medir que el lazo vacía el socket en cada despertar (lee hasta `EAGAIN`) y entrega la tanda entera, para que una tormenta cueste un despertar y no uno por mensaje; informar mensajes por despertar.
- f02.040: Dar prioridad dentro de una misma tanda a la respuesta de un pedido del foco por sobre las señales de prioridad baja, y medir que una tormenta de señales no atrasa esa respuesta.
- f02.041: Evaluar una espera activa breve antes de dormir en `epoll`, solo durante la ventana de interacción que sigue a una tecla, y adoptarla únicamente si baja el percentil 99 con un costo de cpu medido y aceptable en batería.
