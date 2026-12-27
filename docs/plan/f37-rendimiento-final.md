# f37: rendimiento final

objetivo: exprimir cada milisegundo, con datos.

crates: todos.

depende de: f33.

terminado cuando: los objetivos de latencia se cumplen en el equipo físico y las pruebas de regresión los vigilan.

esta fase ya no es el primer momento en que se mira el rendimiento: la compuerta f37.019 queda adelantada por f01.031, y f37.001 a f37.005 se corren desde que existe el esqueleto andante (f11.028). acá queda el exprimido final con perfilado, pgo y bolt.

cantidad de puntos: 25.

## puntos

- f37.001: perfilar con `perf` cada escenario de f01.
- f37.002: medir reservas de memoria en el camino rápido y llevarlas a cero.
- f37.003: medir cambios de contexto por tecla.
- f37.004: medir fallos de página tras el calentamiento.
- f37.005: medir fallos de caché en la decodificación de d-bus.
- f37.006: reordenar estructuras por uso.
- f37.007: usar optimización guiada por perfil con carga real.
- f37.008: evaluar bolt sobre el binario.
- f37.009: evaluar un asignador alternativo fuera del camino rápido.
- f37.010: medir el efecto de las páginas grandes.
- f37.011: medir el efecto de `mlockall`.
- f37.012: medir el efecto de `sched_setattr` con porción corta.
- f37.013: evaluar `sched_ext` para el perfil del lector.
- f37.014: medir con la batería activa y en ahorro de energía.
- f37.015: medir bajo carga: compilación, video y navegador.
- f37.016: probar tormentas de eventos con tablas grandes.
- f37.017: probar 24 horas seguidas sin crecer en memoria.
- f37.018: probar 1000 reinicios de aplicaciones.
- f37.019: agregar compuertas de latencia al script de verificación.
- f37.020: publicar la comparación final contra orca.
- f37.021: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f37.022: Medir el primer audio con cada gobernador de cpu y el efecto de `uclamp.min` en los hilos de voz y de núcleo durante la interacción, como alternativa por hilo a `/dev/cpu_dma_latency`.
- f37.023: Medir la latencia de despertar entre hilos con una prueba cíclica propia sobre los anillos, con tiempo real y sin él.
- f37.024: Revisar el presupuesto final: actualizar [latencia.md](latencia.md) con lo medido y cerrar la diferencia etapa por etapa.
- f37.025: Medir percentil 99,9 y máximo en ocho horas de uso simulado; cada pico mayor que el doble del percentil 99 se investiga y queda con su causa escrita.
