# prueba de punta a punta del lector (f11.021)

guion `scripts/end-to-end-tests.sh`. corre en la vm de pruebas, dentro de una sesión GNOME headless con audio nulo, el lector real y la app GTK4 de prueba por un recorrido fijo, y compara lo que dijo el lector contra `docs/pruebas/extremo-a-extremo-lector.esperado`, que está versionado. si algo cambia, falla y muestra el diff.

no va en `scripts/verify_project.sh` porque necesita escritorio. se corre a mano en la vm antes de integrar cambios del lector.

## cómo se corre

- desde la vm, en la copia sincronizada: `scripts/end-to-end-tests.sh`.
- pide el binario release (`target/release/blindtext`); si no está, compilarlo antes con `cargo build --release -p startup_layer --bin blindtext`.
- opciones: `--binario RUTA`, `--esperado ARCHIVO`, `--salida PREFIJO` (por omisión `target/pruebas/extremo-a-extremo`).
- usa `flock ~/verificar.cerrojo`, así que no pelea con `scripts/vm.sh verificar` ni con otras pruebas de la vm.
- deja, en el prefijo de salida, `.dichos` (lo que dijo el lector, crudo), `.obtenido` (normalizado), `.diff` y `.corrida` (la salida de `scripts/measure-text.sh`).

## qué hace

- levanta la sesión aislada con `scripts/audio-null.sh` y el escenario `atajos` de `scripts/drive-text.py`: decir todo y cortarlo con una flecha, dónde estoy en el campo de texto, en una fila de la lista y en la casilla, y lector+Q para salir; después del cierre manda una flecha sola para comprobar que el teclado vuelve a la aplicación.
- arranca el lector real con `BLINDTEXT_REGISTRAR_DICHOS` puesta: al cerrar, el gancho del lector vuelca lo dicho, una línea por frase con su causa. la variable no cambia nada más y en el lector de todos los días no está puesta.
- normaliza: quita la columna de la causa y descarta el `Main stage, ventana` que anuncia gnome-shell al arrancar la sesión, que no depende del lector.
- compara contra el esperado con `scripts/compare-sayings.py`. gtk selecciona cada fila después de darle el foco: «seleccionado» puede ir en la segunda parte del foco, que no se anota, o solo, justo después de su fila y una sola vez. en cualquier otro lugar, o repetido, es una diferencia.

## cuándo cambia el archivo esperado

el esperado es la fotografía de lo que el lector dice en ese recorrido. si un cambio del lector mejora o empeora una frase, el diff lo muestra línea por línea. para aceptar un cambio nuevo: revisar el diff, copiar el `.nuevo-esperado` de una corrida buena, que ya no tiene la selección tardía de gtk (si una selección se dijo dos veces, ese archivo no se crea), sobre `docs/pruebas/extremo-a-extremo-lector.esperado` y commitear los dos juntos, con el punto del plan que lo motivó.

el recorrido es fijo pero no es un reloj: los pasos esperan 3500 ms. si la vm está muy cargada puede faltar una frase de foco; en ese caso se repite la corrida antes de tocar el esperado.

la sesión de RemoteDesktop de mutter, que da el teclado virtual, falla a veces al crearse. `scripts/measure-text.sh` la reintenta cuatro veces; si las cuatro fallan, el guion repite la corrida entera hasta cuatro veces, porque es un problema del entorno de prueba y no del lector. la comparación no se relaja nunca: el reintento es solo para la sesión que no abrió.
