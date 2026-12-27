# f11: primer lector usable

objetivo: juntar todo: que hable lo que pasa en el escritorio. acá está el hito 1.

crates: `arranque`, `aplicacion`, `presentacion`.

depende de: f04, f05, f06, f08, f09, f10.

terminado cuando: el usuario abre gnome text editor y configuración con tabulador y flechas, y escucha todo, sin orca, y blindtext le gana a orca en los tres escenarios base medidos (f11.033).

orden: f11.028, el esqueleto andante, es lo primero de todo el plan que falta hacer. no espera a que f08, f09 y f10 estén cerradas: usa lo que ya tienen probado.

cantidad de puntos: 34.

## puntos

- f11.001: escribir la composición en `arranque` a mano, con genéricos.
- f11.002: crear el comando `blindtext` con `clap`.
- f11.003: agregar `--compatibilidad orca`, según la decisión d08.
- f11.004: arrancar los hilos con nombres en español.
- f11.005: arrancar antes el audio y decir `lector activo` en cuanto haya voz.
- f11.006: seguir `window:activate`.
- f11.007: seguir `object:state-changed:focused`.
- f11.008: anunciar nombre de ventana.
- f11.009: anunciar ancestros nuevos.
- f11.010: anunciar nombre, rol, estado y posición.
- f11.011: cortar la voz al cambiar el foco.
- f11.012: manejar `object:text-caret-moved` con la línea.
- f11.013: manejar `object:text-changed` para el eco de lo escrito.
- f11.014: implementar eco de teclas básico.
- f11.015: implementar decir todo básico.
- f11.016: implementar dónde estoy básico.
- f11.017: implementar la tecla de salir.
- f11.018: implementar la cola con prioridades.
- f11.019: escribir el servicio `systemd --user` con `Restart=always`.
- f11.020: reiniciar y hablar en menos de un segundo tras un fallo.
- f11.021: crear la prueba de extremo a extremo con gtk4 en sesión headless.
- f11.022: comparar lo dicho contra orca con `output_recorder.py`.
- f11.023: medir los escenarios de f01.
- f11.024: probar con el usuario en la máquina virtual.
- f11.025: anotar todo lo que el usuario pida cambiar.
- f11.026: marcar el hito 1 en `docs/plan/estado.md`.
- f11.027: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f11.028: Armar el esqueleto andante antes que el resto de la fase: una sola ruta de punta a punta compuesta en `arranque` (foco de gtk4, nombre, espeak-ng, pipewire) con marcas de latencia, aunque diga solo el nombre. Todo lo demás de f11 se agrega sobre esa ruta ya medida.
- f11.029: Escribir el lazo del `hilo_nucleo` sin sondeo: duerme en un solo punto de espera y lo despiertan la entrada, el bus y la voz. Medir el despertar, con objetivo de 100 microsegundos en percentil 99.
- f11.030: Hacer que el último foco gane: al llegar un foco nuevo se descarta lo pendiente del anterior en todas las etapas (pedidos d-bus, texto sin enviar y síntesis en curso) con el mismo número de generación. Probar con 30 focos por segundo que solo se sintetiza lo que puede sonar.
- f11.031: Decidir la presentación sin reservar memoria: segmentos en un búfer fijo y textos prestados de `mensajes` y del espejo, comprobado con el asignador contador en el recorrido completo de foco a orden de voz.
- f11.032: Agregar una vía rápida de normalización para el texto simple (letras y espacios, sin dígitos ni símbolos) y dejar la vía completa para el resto; medir las dos dentro del presupuesto E4.
- f11.033: Compuerta del hito 1: no se marca si blindtext no le gana a orca en percentiles 50 y 95 en los tres escenarios base (corte, eco de carácter y flecha en lista), medidos en la misma máquina con f01.
- f11.034: Definir la degradación bajo sobrecarga: si el núcleo se atrasa más que un umbral, descarta anuncios de prioridad baja antes que atrasar el foco; contador de descartes visible en el diagnóstico.
