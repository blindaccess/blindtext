# f40: retiro de orca

objetivo: dejar de necesitar orca. acá está el hito 7.

crates: todos.

depende de: f37, f38, f39.

terminado cuando: el usuario usa blindtext un mes como único lector y no vuelve a orca.

cantidad de puntos: 13.

## puntos

- f40.001: correr toda la comparación contra orca con `output_recorder.py`.
- f40.002: resolver o documentar cada diferencia.
- f40.003: probar cada comando de f32 a mano con el usuario.
- f40.004: probar cada preferencia de f31.
- f40.005: probar un día completo de uso real con blindtext solo.
- f40.006: probar una semana.
- f40.007: probar un mes.
- f40.008: medir fallos por semana.
- f40.009: anotar qué le falta al usuario y volver al plan.
- f40.010: quitar `orca` del equipo de pruebas.
- f40.011: quitar del código todo lo que dependa de orca, salvo los nombres de compatibilidad.
- f40.012: dejar `docs/plan/estado.md` con el retiro confirmado.
- f40.013: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
