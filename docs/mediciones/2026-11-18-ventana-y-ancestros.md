# Ventana activada, ancestros nuevos y estados ausentes (f11.006 a f11.011)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek`, GNOME Shell 48.7 headless, PipeWire 1.6.11 con sumidero nulo y la app GTK4 de `scripts/prueba-aplicacion-gtk.py` con el escenario nuevo `ancestros`. Datos en `2026-11-18-ventana-y-ancestros/`; el PCM crudo del lector quedó en la VM.

## Qué se implementó

- Cada foco arma su cadena de ancestros desde el espejo en un arreglo fijo (`infraestructura_atspi::foco::ancestros_en`, de la raíz al padre, sin reservar), la compara con la del foco anterior con `dominio::ancestros_nuevos` y dice solo los ancestros nuevos antes del objeto, en la misma frase del primer tiempo.
- Qué ancestros se dicen lo decide `dominio::debe_anunciar_ancestro(rol, tiene_nombre)`. Un ancestro que todavía no está en el espejo no se espera: se dice lo que se sabe y el lote completa el espejo para el próximo foco.
- Una ventana activada sin foco adentro se dice sola: a los 150 ms de `window:activate`, si ningún foco canceló el aviso, se dice «nombre, ventana». El plazo entra en el punto de espera único del lazo, sin sondeo. Un foco de cualquier ventana cancela el aviso, y si el foco vigente ya está dentro de la ventana activada no se arma, para no repetirla.
- Los estados que faltaban por ausencia: una casilla sin marcar dice «no marcado» o «no marcada» según el rol y un control deshabilitado dice «no disponible». Los presentes (marcado, expandido, contraído, obligatorio, presionado, seleccionado...) ya se decían.
- Los textos nuevos están en `mensajes` (`escribir_ancestro_foco`, `texto_estado_ausente`), con pruebas.

## Las reglas de ancestros

- Siempre, con su nombre si lo tienen: ventana, ventana de aplicación, ventana interna, ventana de método de entrada, diálogo y alerta.
- Con nombre: panel, grupo, pestaña, panel de opciones, barra de herramientas, formulario y sección. Un panel sin nombre es maquetación y no se dice.
- Por rol aunque no tengan nombre: lista, lista de pestañas, árbol, tabla, tabla en árbol, menú, menú emergente y barra de menús, porque cambian cómo se navega adentro.
- Nunca: relleno, panel raíz, panel de vidrio, panel en capas, separador, la aplicación y el resto de los roles que son solo maquetación o contenido.
- Decisiones sobre la lista del pedido: se sumaron la ventana interna y la de método de entrada a las «siempre» (son ventanas), el panel de opciones a las «con nombre» (es la página de una pestaña) y la lista de pestañas, la tabla en árbol y el menú emergente a las «por rol» (se navegan como sus pares). El catálogo dice «grupo» y «pestaña» para la agrupación y la página de pestaña del pedido; no se cambió el vocabulario de `mensajes`.

## Lo que se dijo en cada paso

Corrida del diagnóstico (`dicho` del interno), que es el mismo lazo del lector real:

- primer foco en la lista: «Ventana uno de prueba, ventana. Opciones, lista. Nombre del archivo, elemento de lista». La etiqueta del `GtkFrame` llega como nombre de la lista, así que el grupo con nombre se oye pegado a la lista.
- fila 2 y fila 3 de la lista: «Carpeta, elemento de lista» y «Formato, elemento de lista», sin repetir ancestros.
- abrir el diálogo: «Aceptar, botón»; el diálogo se anunció aparte como «Diálogo de prueba, ventana» cuando su activación llegó después del foco.
- pasar a la otra ventana: «Ventana dos de prueba, ventana. Continuar, botón».
- enfocar la casilla: «Recordar, casilla de verificación» y a continuación «no marcada».
- marcar la casilla y volver: «Recordar, casilla de verificación» y «marcada».
- abrir la ventana sin nada enfocable: «Ventana vacía de prueba, ventana» a los 150 ms.
- el `Main stage` de gnome-shell aparece en la corrida cuando el teclado virtual activa la ventana: es un foco real del escritorio, no de la app.

El lector real se corrió con el mismo escenario y su audio del sumidero se verificó por correlación con la frase sintetizada (`scripts/correlar-pasos.py`), ventana de cada paso más un segundo a cada lado:

- «Ventana uno de prueba, ventana. Opciones, lista. Nombre del archivo, elemento de lista»: 0,584, 1.981 ms después del paso (la ventana se activó dos segundos después de abrirse).
- «Carpeta, elemento de lista»: 0,553 a los 20 ms; «Formato, elemento de lista»: 0,624 a los 23 ms.
- «Aceptar, botón»: 0,570 a los 277 ms.
- «Ventana dos de prueba, ventana. Continuar, botón»: 0,679 a los 73 ms.
- «casilla de verificación»: 0,570; «no marcada»: 0,817; «marcada»: 0,923.
- «Ventana vacía de prueba, ventana»: 0,593 a los 213 ms.

La frase completa «Recordar, casilla de verificación» no correlaciona (0,285) aunque el audio la dice: la plantilla sintetizada suelta no reproduce la entonación del motor después de la coma. Las dos mitades sí correlacionan.

## Latencias

Tres series cortas de foco (20 eventos, 33 completas cada una), evento de foco a primer cuadro audible:

- p50 15,25 y p95 19,29 ms; p50 16,44 y p95 20,98; p50 15,19 y p95 25,82.
- La etapa donde está el trabajo nuevo, evento recibido a foco resuelto (cadena de ancestros y frase), mide 15,8 a 17,6 µs de mediana contra 13,4 µs de la medición anterior: unos 2 a 4 µs.
- El resto de la diferencia con la serie de `2026-11-18-lector-real.md` (p50 11,49) está en la espera del búfer de audio (primer pcm a primer cuadro entregado, 10,7 a 11,9 ms de mediana), que varía entre corridas: la misma serie midió 11,49 y 15,41 en documentos anteriores. Sin cortes de audio ni descartes por sobrecarga en las tres series.

Flecha dentro de la lista (dos series de 12, n=26 con las marcas internas):

- p50 13,09 y p95 21,51 ms, contra 11,45 y 23,12 de `2026-11-18-lector-real.md`. La medición externa por correlación da p50 17,43 y p95 721 porque en cada serie una flecha coincide con una frase repetida más adelante en la ventana, el falso positivo ya documentado en `2026-11-18-hueco-continuacion.md`; por eso se informan las marcas internas.

Reservas: con `--features contar-reservas`, `reservas_foco: focos_medidos=36 focos_con_reservas=2 maximo_reservas_foco=1`: solo el calentamiento, como en f11.031. El búfer del primer tiempo creció a 1024 bytes y la bitácora reserva lo mismo por ranura; la frase con ancestros no reserva.

## Qué puntos quedan completos

- f11.006, seguir `window:activate`: la activación ya arrancaba el precalentado y ahora además arma el aviso de la ventana; verificado con la app.
- f11.007, seguir `object:state-changed:focused`: verificado con cada paso del escenario.
- f11.008, anunciar el nombre de la ventana: la ventana sin foco se dice a los 150 ms y la del cambio de ventana sale como ancestro.
- f11.009, anunciar ancestros nuevos: reglas, cadena fija y frases verificadas.
- f11.010, nombre, rol, estado y posición: los dos tiempos ya estaban; se agregaron «no marcado» y «no disponible» y se verificaron «no marcada» y «marcada».
- f11.011, cortar la voz al cambiar el foco: cada foco corta la frase anterior; en las series no quedó audio acumulado y los cortes por tecla siguen midiéndose.

## Límites y lo que no se midió

- La sesión de RemoteDesktop del teclado virtual falla a veces en esta VM («mutter no creó la sesión de RemoteDesktop»); los guiones reintentan y cada corrida válida es una en la que la sesión se abrió.
- El orden entre la activación del diálogo y su foco cambia entre corridas; según cuál llegue primero el diálogo se dice como ancestro o como aviso de ventana, nunca las dos cosas. En una corrida del lector el diálogo no se dijo porque su foco llegó antes y el espejo todavía no lo conocía.
- Las series de latencia son cortas y de un solo escenario; el p50 de foco varía entre corridas en esta VM.
- No se probaron botones deshabilitados en una app real: «no disponible» se prueba en `dominio` y `mensajes`, no en audio.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM `cargo build --release -p arranque --bin blindtext`.
2. Lector real: `flock ~/verificar.cerrojo scripts/medir-ancestros.sh --salida PREFIJO --comando lector`; diagnóstico con la frase exacta: `--comando hablar-foco`.
3. Frases por paso: `python3 scripts/correlar-pasos.py PREFIJO.pcm PREFIJO.pasos --esperado "ventana-dos=Ventana dos de prueba, ventana. Continuar, botón" ...`.
4. Latencias: `scripts/pruebas-hablar-foco.sh --eventos 20 --binario target/release/blindtext --salida FOCO.txt` y `target/release/blindtext diagnostico latencia FOCO.txt`; flecha con `scripts/medir-externo-foco.sh --sujeto blindtext --escenario flecha --eventos 12 --binario target/release/blindtext --salida FLECHA`.
5. Reservas: compilar con `cargo build --release -p arranque --bin blindtext --features contar-reservas` y leer la línea `reservas_foco` del cierre.
