# El texto del cursor, el eco del borrado y las teclas que no escriben (f11.012 a f11.014)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek`, GNOME Shell 48.7 headless, PipeWire 1.6.11 con sumidero nulo y la app GTK4 de prueba con el escenario nuevo `texto`: un `GtkTextView` largo cuya primera línea es «linea uno», la segunda está vacía y la tercera dice «linea tres», y una entrada de una línea. Las teclas las manda el teclado virtual de `scripts/teclado-virtual-gnome.py` desde `scripts/conducir-texto.py`. Datos en `2026-11-18-texto-y-cursor/`; el PCM del lector quedó en la VM.

## Qué se implementó

- Al llegar `object:text-caret-moved` del objeto enfocado, el lazo decide la granularidad por la última tecla de navegación de los últimos 250 ms: flechas verticales, avance y retroceso de página y Ctrl+Inicio o Ctrl+Fin piden la línea; las flechas horizontales, Inicio y Fin piden el carácter; Ctrl+flecha horizontal pide la palabra. Sin tecla reciente no se dice nada.
- El texto se pide con `Text.GetStringAtOffset` por la misma sesión del lote de foco, sin bloquear, con un solo pedido en vuelo y el último movimiento gana. El texto entra en un búfer fijo de 4 KiB y el pedido se reutiliza.
- Se dice el carácter por su nombre, la palabra o la línea normalizada; la línea vacía dice «en blanco» (se detecta por el rango que devuelve el toolkit cuando el cursor cae en una línea en blanco, porque GTK devuelve la línea siguiente).
- El eco del borrado: `text-changed:delete` dice el carácter borrado, o el texto si el evento trae más de uno; nunca en contraseñas. El eco del insertado ahora nombra los caracteres con `mensajes::escribir_caracter`.
- Las teclas que no escriben no hacen eco (f11.014), con prueba de `caracter_de_eco`.
- Etapas 141 a 145 (tecla, cursor recibido, texto recibido, orden a la voz y primer cuadro audible) y sección propia en `blindtext diagnostico latencia` (`latencia_texto`, `texto_total`).

## Lo dicho en cada paso

Corrida del diagnóstico (mismo lazo que el lector; `dicho` del interno):

- primer foco en el campo: «Texto de prueba, ventana. texto».
- bajar a la línea vacía: «en blanco»; bajar a la tercera: «linea tres».
- subir a la vacía: «en blanco»; subir a la primera: «linea uno».
- Inicio: «l»; flecha derecha: «i»; otra flecha derecha: «n».
- Ctrl+flecha derecha: «linea»; Ctrl+flecha izquierda: «linea» (el borde de palabra devuelve la palabra que termina ahí).
- escribir «a»: «a» (eco confirmado); retroceso: «a» (el carácter borrado); escribir «b»: «b»; suprimir: «l» (borró la ele).
- Tab pasa a la entrada; escribir «c»: «c»; Enter en la entrada, Escape y F1: nada.

Lector real, mismo guion, correlación de su audio del sumidero con la frase sintetizada (ventana del paso más un segundo a cada lado):

- «en blanco» a los 33 ms, 0,479; «linea tres» a los 15 ms, 0,799; «en blanco» la segunda vez 0,399, justo debajo del umbral de 0,4; «linea uno» a los 23 ms, 0,536; «linea» a los 59 ms, 0,631.
- Las letras sueltas («l», «i», «a»...) no se correlacionan: una sola letra no alcanza para la plantilla. Quedan verificadas por la bitácora del diagnóstico, que es el mismo texto que manda el mismo camino.

## Latencias

Serie de 32 flechas abajo en el `GtkTextView` (cada una con su movimiento de cursor y su frase), con `blindtext diagnostico latencia` sobre las marcas del texto:

- tecla a primer cuadro audible (`texto_total`): p50 15,92 ms, p95 24,43 ms, p99 26,12 ms; 32 causas completas, ninguna incompleta, sin marcas perdidas.
- Por tramo: tecla de navegación a cursor recibido p50 0,295 ms; cursor recibido a texto recibido 0,352 ms; texto recibido a orden a la voz 0,0097 ms; orden a primer cuadro audible 15,24 ms. El último tramo es la espera del búfer del grafo de audio, la misma que domina el foco.

Reservas: con `--features contar-reservas` y dos corridas de flechas (24 y 48 movimientos), `reservas_foco` da `focos_medidos=3 focos_con_reservas=1 maximo_reservas_foco=2` y `1` en la segunda: la única reserva es la del primer pedido de texto (el arreglo del lote vuelve a crecer una vez); los movimientos siguientes no reservan.

## Qué puntos quedan completos

- f11.012, `object:text-caret-moved` con la línea: implementado y medido en las tres granularidades.
- f11.013, el eco de lo escrito con `object:text-changed`: la inserción ya estaba; el borrado con retroceso y con suprimir quedó completo y verificado.
- f11.014, el eco de teclas básico: modo inmediato ya existente; las teclas que no escriben no hacen eco y Enter en un campo de una línea no dice nada, con prueba y corrida.

## Límites y lo que no se midió

- Solo se probó un `GtkTextView` de GTK 4.18 en GNOME headless; no se probaron Qt, navegadores ni campos con texto enriquecido.
- La comparación con Orca no se hizo: la receta de speech-dispatcher no estaba armada para este escenario y quedó afuera del tramo.
- La correlación de letras sueltas no es fiable; la evidencia de los caracteres es la bitácora.
- El carácter en el borde de palabra devuelve la palabra anterior en `Ctrl+flecha`; es el criterio del toolkit y no se normalizó.
- La sesión de RemoteDesktop del teclado virtual falla a veces en esta VM; los guiones reintentan y las corridas válidas son las que abrieron la sesión.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM `cargo build --release -p arranque --bin blindtext`.
2. Pasos: `flock ~/verificar.cerrojo scripts/medir-texto.sh --salida PREFIJO --comando hablar-foco` (o `--comando lector`).
3. Latencia: `--modo flecha --repeticiones 32`; después `target/release/blindtext diagnostico latencia PREFIJO.interno`.
4. Frases del lector: `python3 scripts/correlar-pasos.py PREFIJO.pcm PREFIJO.pasos --esperado "bajar-a-tres=linea tres" ...`.
5. Reservas: compilar con `--features contar-reservas` y leer la línea `reservas_foco` del cierre.
