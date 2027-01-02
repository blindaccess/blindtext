# Cambios

## 1.08.28

- Si Daniela pasa al procesador y el aviso no se puede escribir en el registro, el lector sigue hablando en vez de cerrarse.
- Si una selección no se pudo leer, se vuelve a preguntar y, si no hay caso, se avisa. También con el foco en un botón
  dentro de la página.
- El nombre que viene de una etiqueta y el mensaje de error de un campo avisan cuando hay más texto, y no cortan un número
  por la mitad. La etiqueta se espera más en un equipo lento.
- Si el valor de un control cambia mientras la frase espera a la voz, se dice solo el nuevo.
- Que un diálogo bloquee el resto de la ventana se oye aunque todavía no se haya dicho el nombre del control.
- Firefox dice la pestaña nueva aunque a la vez cambien las sugerencias de la barra de direcciones.
- En una página, dos mensajes iguales de un chat se dicen los dos, y una palabra borrada se avisa si la página lo pide.
- Al entrar en una lista muy adentro de otras se dice solo esa, y no la salida y la entrada de todas.
- La lectura de corrido no se saltea una última oración de un solo carácter.
- El eco de palabra funciona si la palabra termina en un emoji, y el de letras no pierde la segunda si se escribe rápido.
- Cortar una frase y borrar una letra enseguida dice «Cortado» y después la letra, aunque la aplicación tarde.
- Con el eco apagado, una terminal lenta ya no repite las letras.
- Cada ventana minimizada se anuncia al volver, aunque haya varias.
- El final de una barra de progreso y las notificaciones del escritorio no se pierden si la aplicación tarda en contestar.
- La barra de estado no lee sus partes en un orden viejo.
- En inglés, el error de `--echo` nombra los mismos valores que la ayuda; en español, la ayuda ya no mezcla inglés.
- Los instaladores y desinstaladores tratan mejor lo que encuentran a medias o cambiado por otro programa.

## 1.08.27

- Si elegís Bloq Mayús como tecla del lector mientras la tenés apretada, ya no queda trabada en la aplicación.
- Si el audio vuelve justo cuando se vencía la espera, el lector sigue hablando y no da la salida por perdida.
- Lo que se preparó de una ventana no se usa cuando el foco ya está en otra aplicación.
- Si un campo cambia de lugar mientras se lo pregunta, se dice dónde está ahora.
- Con la zona horaria del equipo dañada, el lector no dice una hora ni una fecha equivocadas.
- Un ZIP de voz que no se puede descomprimir porque hay un archivo con el mismo nombre avisa y dice qué hacer.
- Al quitar las voces o la voz de la pantalla de ingreso se borran solo las carpetas que creó el instalador. Una carpeta
  tuya se queda aunque esté vacía.
- Si Daniela ya estaba instalada de antes, al desinstalar también se reconocen sus archivos.
- Cuando vuelve Orca, el instalador dice qué hacer si no lo oís.
- La ayuda de los diagnósticos está en español, y un dato de memoria que no se pudo leer se dice en vez de mostrar un cero.
- Hay una guía para avisar en privado de una falla de seguridad, otra de trato, y el código y los guiones están enteros
  en inglés para quien quiera colaborar.

## 1.08.26

- Si un botón cambia de nombre justo cuando recibe el foco, se dice también el nombre nuevo.
- Una voz de Piper dice cada vocal de un diptongo que no conoce, y sirve aunque le falte la vocal con que se la prueba.
- Con Piper, una orden que pediste no espera a que se prepare la línea siguiente de la lectura.
- Mantener Insert después del doble toque ya no escribe una letra y ejecuta su orden a la vez.
- Una letra que la aplicación no confirmó no suena en otro campo.
- Un control que está muy adentro de la ventana y no se pudo leer se avisa.
- Después de perder la conexión con las aplicaciones no se dice una frase del foco anterior.
- Una sugerencia de la barra de direcciones no se anuncia como texto pegado.
- Una flecha no lee en un documento lo que correspondía a otro.
- La revisión de una página vuelve a la línea en que estabas aunque haya otra igual, o si la celda cambió de lugar.
- El destino de un enlace y el título de una página que terminó de cargar avisan cuando no están completos.
- El aviso de que cargó la página principal no se pierde si trae muchos marcos.
- Bloq Mayús se anuncia aunque el cambio llegue tarde.
- «Anterior», en los avisos, no salta al más nuevo si entra una notificación en el medio.
- Al borrar texto se dice lo que se borró y no lo que quedó en su lugar.
- Las etiquetas de un diálogo de GNOME no se dicen después de cambiar de aplicación.
- La terminal no dice una letra con el eco apagado.
- Daniela avisa si no puede usar el dispositivo que elegiste.
- El instalador no se olvida de las cuentas que necesitan voz en la pantalla de ingreso si se corta la luz, ni cambia un
  perfil de VS Code que no es el que había guardado.
- Un ZIP de voz con un comentario raro al final se abre igual.
- La ayuda de teclas dice lo que de verdad contestan los atajos de la carga del equipo y de las teclas de bloqueo.
- Si la primera instalación falla, Orca vuelve a arrancar solo aunque hubiera restos de un servicio roto.

## 1.08.25

- Una voz de Piper ya no se saltea una oración entera sin avisar: si el equipo la devuelve vacía, se vuelve a pedir.
- Una notificación que espera su turno no se pierde si falla la frase que viene después y se abre una ventana.
- Una letra escrita en una aplicación no salta en la página si llega justo cuando cambia el modo web.
- Con el teclado propio, el lector suelta el teclado si cambiás de sesión en el medio, y también si en la misma terminal
  entra otra persona o abrís una sesión de texto.
- Una casilla marcada a medias dice cómo queda cuando deja de estarlo, y nunca «marcada, parcialmente marcada».
- Una rama que dice estar abierta y cerrada a la vez se anuncia recién cuando se sabe cómo quedó.
- Si muchas cosas cambian juntas en el foco, no se pierde el último cambio. Tampoco se pierden avisos si llegan muchos.
- Una barra de progreso que terminó se anuncia aunque otra no pare de cambiar.
- Dos órdenes que dan con el mismo error en un editor se contestan las dos.
- Un error de ortografía que sigue no se anuncia como quitado.
- Al enchufar el equipo en silencio, la salida de audio se despierta sola.
- Un ZIP de voz dañado, o una carpeta con miles de archivos, no esconde las voces que sirven.
- En una voz de Piper con más de ocho hablantes, los que siguen al octavo se pueden elegir por su nombre. Con la tecla
  que recorre las voces siguen saliendo los primeros ocho.
- Una voz en otro idioma recibe la pronunciación de su idioma, también si se llama Daniela.
- Dos avisos seguidos no se comen el comienzo de la frase con Piper.
- Al volver hacia atrás en la lectura continua no se pierde el final de una oración larga.
- El eco de lo escrito no pierde letras después de un emoji cuando la aplicación reescribe todo el texto.
- Si no se llega a leer una selección que cambió, el lector lo dice en lugar de callarse.
- La rueda del teclado no se pierde al soltar la captura, y una pulsación no se repite ni se pierde.
- Si la conexión con las aplicaciones está llena, la lista de acciones, el formato y la revisión esperan su lugar.
- Un elemento que no contesta no esconde a los que siguen en la página.
- Una cifra larga de una celda no se corta por la mitad, que cambiaba el valor.
- Una notificación conocida se anuncia aunque la aplicación conteste algo ilegible.
- Llevar el foco a la revisión no activa otro campo si la línea elegida desapareció: el lector avisa y no mueve el foco.
- Una barra de progreso que no sabe cuánto falta dice «indeterminada» y no «parcialmente marcada».
- Al volver de una aplicación dormida se repite el control que quedó a medio decir.
- Después de un enlace que salta dentro de la página, la lectura sigue en el destino y no vuelve al lugar anterior.
- El tono de falta de ortografía no suena por una letra que ya dejaste.
- El aviso de que Orca toma el teclado se oye también si la aplicación en foco está dormida.
- «Botón predeterminado» no nombra un botón que la aplicación ya marcó como viejo.
- Si un campo pasa a ser contraseña, lo que esperaba para decirse no se dice: la selección, lo que silenciaste con
  Control, la salida de una terminal, una línea de la página que se lee sola o la etiqueta del campo.
- No se dice en una ventana lo que era de otra: una línea pedida con las flechas, un borrado, el título de una pestaña o
  de un documento que terminó de cargar, un aviso de la aplicación o una celda.
- El navegador de objetos no se mueve si cambiaste de ventana antes de la respuesta, y no activa un objeto que la
  aplicación ya marcó como viejo.
- «Barra de estado» y «botón predeterminado» no toman los de un diálogo que cuelga de la ventana.
- «Dónde estoy» usa el nombre de ahora de la etiqueta y no corta una cifra por la mitad.
- El último valor de un deslizador, el fin de una barra de progreso, el encabezado de una tabla, el nombre elegido con
  Alt+Tab o el de una pestaña se vuelven a pedir si la aplicación no contestó o no había lugar.
- Una casilla que cambia mientras su nombre espera la voz dice cómo quedó.
- Una ventana que tarda en conocerse se anuncia igual, con el título que trajo.
- El espacio escrito en una terminal no se pierde si la voz está ocupada.
- Sin bus de sesión, el lector avisa que no tiene atajos.
- Al llevar el foco a la revisión, el lector ya no dice «vista parcial» si el foco se movió bien.
- El proyecto usa Rust 1.101.0.

## 1.08.24

- El instalador avisa si el sistema usa PulseAudio, como Debian con Xfce, y ofrece poner PipeWire en su lugar. Antes
  quedaban los dos y el lector podía quedarse sin voz. Si no aceptás, no instala nada.
- Un aviso de una página no se dice si está dentro de una contraseña, por más contenedores que haya en el medio.
- Un aviso que esperaba lugar en la voz, o que se vuelve a pedir, no se dice si lo que lo escribió pasó a ser una
  contraseña.
- Con el corrector de Thunderbird, un nombre recibido mientras la etiqueta fue una contraseña no se dice.
- «Decir la selección» no lee letras que no están seleccionadas si la aplicación contesta con más texto del pedido:
  dice que no se puede leer.
- En una página larga que cambia muchas veces, la revisión vuelve a leer el texto nuevo y no se queda con el viejo.
- Si una aplicación se cierra mientras contesta, su pregunta termina ahí y no toma la respuesta de otra.
- Varias aplicaciones que se cuelgan al arrancar ya no frenan el lector durante segundos: entran después, con el lector
  andando.
- Con el teclado propio, Control+C sigue siendo Control+C si las teclas llegan justo cuando el lector prueba el teclado.

## 1.08.23

- Lo que se escribe en un texto que está dentro de un campo de contraseña no se dice, y tampoco lo que ese texto anuncia.
- Lo pegado, cortado o borrado no se dice si el lugar donde estaba pasó a ser una contraseña mientras se esperaba otro
  dato.
- Al salir de una lista u otra zona de una página, su nombre se dice solo si todavía es esa zona.
- El contenido del portapapeles no se lee encima de otra ventana si llegó tarde.
- Con una tecla sostenida en Plasma, el lector ya no corta su propia respuesta ni confunde la tecla siguiente.
- Un texto muy largo con una voz de Piper se lee entero.
- Si el sistema está ocupado un momento y no recibe un aviso del lector, el lector sigue y se lo manda después.
- En el ingreso de SDDM no queda un lector hablando si la pantalla se cerró apenas se abrió, o si no aparece ninguna.
- Quitar el lector no borra una extensión del menú de Cinnamon ni una regla del teclado que alguien cambió, aunque falte
  o esté cortado el registro de la instalación.

## 1.08.22

- «Decir la selección» ya no afirma que no hay nada seleccionado en un campo de texto que en ese momento no se puede
  leer: dice que no se sabe.
- Si se perdieron avisos de una aplicación, una respuesta anterior ya no vuelve a dar por buena la etiqueta vieja del
  campo.
- Una aplicación colgada ya no frena el arranque ni las teclas: el lector espera medio segundo a todas juntas y toma a
  las que faltan después. Si se cae la conexión con las aplicaciones, volver a conectarse tampoco frena las teclas.
- El teclado propio del lector no deja una tecla apretada si llegó justo al tomarlo o si se perdieron avisos, y no pasa
  a otro escritorio si hay más de uno abierto.
- Una celda sin nombre dice el texto de su párrafo, también al ir a ella sola y no solo al leer la fila.
- Un control ya no dice «contraído» y «expandido» a la vez.
- El aviso largo de una aplicación, el nombre largo de un enlace elegido y un dato largo de una tabla dicen que hay más
  texto. Dos datos de una tabla que empiezan igual se dicen los dos.
- Una línea con mucha sangría ya no se da por vacía si después tiene texto.
- «Leer todo» avisa al final si el navegador dio solo una parte de la página.
- Los avisos de una página se oyen aunque el foco esté dentro de muchos contenedores.
- El resumen de una página avisa si no se pudo hacer o si le puede faltar un formulario. La lista de encabezados, enlaces
  y demás ya no se da por completa si el navegador dejó uno afuera.
- En la revisión de una página, buscar o ir al foco manda sobre un salto anterior que no llegó.
- La revisión de Chrome lee bien una línea con emojis.
- Si la voz está llena, lo que se averigua de un control se dice detrás de su nombre, y no se pierde.
- «Dónde estoy» detallado distingue una barra de estado que no se pudo leer de una que no está.
- Una selección que no se puede leer se avisa siempre, y una palabra que no se pudo leer al escribir, en su campo.
- Una voz que no se pudo guardar no se da por guardada. Si vuelve Daniela, Insert+0 vuelve a la voz mixta.
- La voz de navegación tiene que hablar español, como Daniela. Un texto muy largo con la voz mixta se lee entero. Una voz
  de Piper con varias personas ofrece a todas aunque también esté partida en dos archivos.
- Los instaladores no se quedan esperando si alguno de sus registros no es un archivo común, y al quitar la vista de
  Thunar o una cuenta del ingreso no tocan lo que no cambiaron.
- Por dentro, el lazo del lector ya no conoce a ningún adaptador: el teclado, la sesión, la voz y las aplicaciones son
  puertos. La verificación compara la velocidad con la versión anterior.

## 1.08.21

- Lo que esperaba lugar en la voz no se dice si el campo pasó a ser una contraseña: una línea, una letra, el texto de
  «leer todo», una selección o el valor de un control. El nombre del campo sí se dice.
- Activar usa lo último que se dijo, y no una celda leída antes desde otro lugar.
- Una voz de Piper de una sola persona que trae su hablante adentro vuelve a cargar.
- Los instaladores reconocen un programa viejo por su contenido y no por su nombre. Uno que no conocen queda, y al
  actualizar se guarda una copia.
- Si la primera instalación falla, Orca vuelve a arrancar aunque hubiera un programa tuyo en el lugar del lector.
- Si no se puede instalar Daniela, la voz elegida sigue siendo la de antes.
- Al quitar la voz de la pantalla de ingreso, un ajuste que no se sabe de quién es queda. Una instalación cortada no
  deja a LightDM llamando a un programa que no está.
- Quitar el lector no cambia los ajustes de VS Code si su enlace lleva ahora a otro archivo.
- Quitar OpenVINO no toca una copia que esté en otra carpeta.
- El texto en inglés de la carpeta de voces avisa que una voz de RHVoice necesita también el archivo de su idioma.
- Una aplicación que contesta algo de otro tipo ya no hace ejecutar una acción, ni decir un nombre que no es, ni callar
  un enlace, una notificación o una fila. Lo que no se pudo leer se vuelve a pedir o se avisa.
- Una notificación del escritorio que no llega a dar su texto igual se avisa, también la de los escritorios viejos.
- El nombre de una fila que quedó por la mitad avisa que falta una parte.
- El tachado se dice solo cuando lo hay, y se avisa cuando termina.
- Al arrancar, el lector encuentra el foco aunque la ventana tenga muchos objetos y alguno esté vacío.

## 1.08.20

- Por dentro, las reglas del lector empiezan a separarse en piezas con su propio estado y sus pruebas: lo que espera
  la voz, leer todo, la selección, las barras de progreso, las regiones vivas, lo último que se dijo del foco y las
  letras que se escriben. Lo que se escucha es lo mismo.

## 1.08.19

- Repetir una desinstalación ya no borra lo que la primera dejó por ser tuyo, ni en el lector ni en Daniela.
- Si falla una instalación, cada archivo vuelve a como estaba, también un enlace o uno que no existía.
- Instalar Daniela guarda una copia si había un archivo tuyo, y quitarla no toca los archivos de OpenVINO que cambiaste.
- Desde una consola, el desinstalador no toma por tuyo el Orca de otro escritorio.
- La voz de la pantalla de ingreso no cambia un ajuste que ya estaba, y si falla vuelve atrás entera.
- El nombre de una contraseña no se dice por otro control que la nombra, y su valor o lo que se escribió en ella tampoco.
- «Leer todo» avisa si la página o la voz no dieron una parte, y no la da por terminada.
- Activar en una tabla usa la celda que se acaba de oír, y no la anterior.
- Una flecha pregunta otra vez si la aplicación contestó algo que no se entiende.
- Un nombre muy largo se dice en palabras enteras y con «hay más texto»: en el foco, una fila, una pestaña, un título, un aviso, una barra de progreso y la terminal.
- La barra de estado dice sus partes aunque las primeras estén vacías, y distingue una vacía de una que no está.
- Al minimizar una ventana se dice su título de ahora.
- Un subrayado de un tipo desconocido no se anuncia como quitado.
- Si el eco de una palabra no llega, el lector lo dice.
- Elegir eSpeak después de una voz que falló queda guardado.
- La revisión y la lectura miden bien una línea larga con emojis.
- El reintento del servicio se espacia hasta un segundo si el lector falla una y otra vez.
- Corregidos los primeros 98 hallazgos de la lectura entera de la 1.08.18.

## 1.08.18

- La tecla de voces no se traba si una voz tiene un nombre muy largo o falla al cargar.
- «Leer todo» sigue si una línea no tiene sonido, y una voz que se recupera sigue hablando.
- El lector no vuelve a callarse por un aviso atrasado cuando Orca ya se fue.
- Volver enseguida a un control o a una ventana dice dónde se quedó, y no el lugar intermedio.
- Una notificación, una selección o un «valor inválido» que tardan en contestarse se dicen igual, aunque sea con un aviso general.
- El nombre de algo privado no se dice después, aunque el objeto haya salido de la pantalla o vuelva a ser público.
- Al borrar rápido, las letras se dicen en su orden, y el eco no pierde una letra ni una palabra si la voz está ocupada.
- Después de un emoji, la revisión y la lectura quedan en la letra correcta.
- La revisión no se saltea el comienzo de una línea ni inventa una vacía. Una línea muy larga se lee entera aunque tarde.
- Lo que se recortó por largo se avisa: un nombre, un encabezado, una celda, una selección o una ruta en la terminal.
- Cerrar una rama dice «contraído» una sola vez, y la cantidad de elementos de una lista es la de ahora.
- El lector no nombra Bluetooth si el sonido sale por un cable, y no cuenta el cargador como otra batería.
- Una voz de Piper o de RHVoice mal copiada no tapa una buena, y se explica qué nombre se puede usar.
- El instalador guarda una copia si en el lugar del programa había un archivo tuyo, y el desinstalador deja lo que cambiaste.
- Desinstalar Daniela quita solo sus archivos, y las otras voces de Piper siguen teniendo su biblioteca.
- El instalador cierra solo el Orca que él mismo despertó, y avisa si en Xfce el lector no va a arrancar solo.
- Si falla una consulta a Thunar, a Plasma o a la pantalla de ingreso, no se cambia ni se borra nada a ciegas.
- Corregidos los primeros 89 hallazgos de la lectura entera de la 1.08.16.

## 1.08.17

- El lector es el mismo que en la 1.08.16. Cambian la presentación del proyecto y el botón para apoyarlo.

## 1.08.16

- En las listas de GTK, como la de archivos de Thunar, se lee la fila entera. Antes decía «celda» sin el nombre del archivo.
- El instalador prepara también Xfce: el arranque del lector, el permiso del teclado y la vista de Thunar que se puede leer.
- Si Plasma se instala después que BlindText, el lector arranca igual ahí.
- Al instalar en GNOME ya no quedan Orca y BlindText hablando a la vez.
- VS Code queda preparado aunque nunca se haya abierto.
- La pantalla de ingreso de GNOME habla sola después de ponerle la voz, sin activar nada aparte.
- Si la voz elegida no cargó y habla eSpeak, Insert+0 vuelve primero a la elegida.
- Un aviso de una página espera a que se sepa que nada a su alrededor es privado.
- Lo que no entró en la voz no se dice en otro programa: una palabra escrita, un cambio de estado o una lectura retomada.
- Dos letras borradas juntas se dicen las dos, y el título de una ventana que ya no está adelante no se dice.
- Si no se pudo saber la selección, el lector no dice que no hay ninguna.
- Una ruta larga sin espacios se lee en la terminal, hasta donde entra.
- Con el teclado propio, un atajo sigue siendo un atajo después de una pérdida de teclas, y otro lector no hereda las teclas apretadas.
- En Plasma, mantener Insert y flecha abajo en una página no repite «leer todo».
- En COSMIC los comandos no escriben letras con Bloq Mayús o Bloq Num activados.
- Agregar al portapapeles no le pasa el texto a otro gestor.
- Corregidos los últimos 53 hallazgos de la lectura entera de la 1.08.13.

## 1.08.15

- En una computadora lenta y recién encendida, el lector espera a la voz elegida. Antes, si tardaba más de cinco segundos, hablaba eSpeak hasta el próximo arranque.
- Un enlace, una etiqueta, un aviso o una celda que pasa a ser privado mientras se consulta no se dice. Tampoco presta su nombre a otro control.
- Si se pierden avisos del sistema, el lector vuelve a comprobar el foco y no confía en respuestas anteriores a la pérdida.
- «Dónde estoy» no anuncia el contenedor anterior de un objeto que cambió de lugar.
- La revisión no omite las líneas que siguen a una muy larga, y el final de una línea con texto no se dice como línea vacía.
- Una búsqueda en una página que todavía se lee no da por descartado lo que falta.
- Si el enlace al que se salta desaparece, el lector lo dice. Si no se pudieron leer las acciones de un control, no dice que no tiene.
- Revisar un campo ya no cambia el punto de lectura de la página.
- Borrar varios caracteres invisibles se anuncia.
- El saludo nombra a Orca solo si es Orca quien tiene el teclado.
- El aviso de reiniciar Chromium se dice aunque la computadora esté muy ocupada.
- Si una de las baterías no se puede leer, el lector lo aclara junto al porcentaje. Tampoco dice que está enchufada sin saberlo.
- Dos personas con el mismo nombre en una voz de Piper se pueden elegir por separado.
- Al buscar voces nuevas no se borra ninguna carpeta que no sea del lector, y una descarga incompleta no se usa.
- Corregidos 85 hallazgos más de la lectura entera de la 1.08.13.

## 1.08.14

- Al cambiar de voz con Insert+0 el teclado no espera a que se guarde la elección.
- Un cambio de selección que no se pudo leer se dice igual, sin el texto, y no queda callado.
- El destino de un enlace se vuelve a preguntar si el programa tarda en contestar.
- Una selección nueva olvida las opciones de la anterior.
- Una voz de Piper cuyo nombre de archivo es demasiado largo lo avisa y dice qué hacer.
- Una voz de Piper con varias personas solo ofrece las que su archivo puede usar de verdad.
- El instalador anota cada archivo que deja y al desinstalar quita solo esos. Una copia que no puede volver a su lugar se conserva.
- `install-login-reader.sh disable all` saca la voz de la pantalla de ingreso para todas las cuentas.
- Si se detiene el lector de la pantalla de ingreso mientras arranca, termina bien.
- El ajuste de VS Code conserva los comentarios del archivo.
- Dos mediciones de Daniela a la vez ya no mezclan sus resultados.
- Las pruebas con programas reales exigen cada respuesta en su paso, y las mediciones terminan a tiempo.
- Corregidos los primeros 81 hallazgos de la lectura entera de la 1.08.13.

## 1.08.13

- Al cambiar de voz con Insert+0 el teclado sigue andando mientras se descomprimen las voces nuevas.
- La voz elegida se conserva aunque se agregue o se quite otra calidad de la misma, y una copia incompleta no tapa a la completa.
- Una voz de Piper no habla si eSpeak no tiene su idioma: antes podía decir otras palabras.
- Si la voz elegida no carga, el aviso se dice en el idioma de la sesión.
- Insert+0 funciona también si el lector arrancó con `--voice`. En un diagnóstico no cambia la voz ni las preferencias.
- Si por la velocidad habla eSpeak en lugar de Daniela, el lector lo dice.
- La selección, la pestaña y el enlace se dicen aunque el programa esté muy ocupado, y nunca sobre otro control.
- El lector no avisa un cambio de Bloq Mayús que no hubo, y encuentra las luces aunque no pueda leer los teclados.
- Al cambiar de teclado, Bloq Mayús y Bloq Num no se activan dos veces.
- El instalador no reemplaza ni borra archivos del usuario, y quitar Daniela no deja sin biblioteca a las otras voces.
- La voz de la pantalla de ingreso sigue mientras otra cuenta la necesite. Si una actualización falla, siempre se puede entrar.
- El paquete lleva solo los archivos previstos de las voces.
- Corregidos 43 hallazgos de la lectura de la 1.08.12.

## 1.08.12

- Voces en una carpeta: se deja la descarga de Piper o de RHVoice en `BlindText` y el lector la toma. Insert+0 pasa de una a otra.
- Bloq Mayús y Bloq Num dicen si quedaron activados o desactivados.
- La pantalla de ingreso de Linux Mint habla.
- Corregidos 48 hallazgos de la lectura de la 1.08.11.

## 1.08.11

- En LibreOffice Writer se lee el renglón al pasar de un párrafo a otro, y la celda con Tab. Antes decía «párrafo».
- En Thunderbird se dice siempre lo que se selecciona. Antes, justo después de escribir, a veces no se decía nada.
- La primera letra, la confirmación de una acción y los avisos que se dan una sola vez esperan si la voz está ocupada.
- «Dormida» siempre se confirma, y dormir una aplicación no despierta a otra.
- Al retomar con Control no se saltea ninguna frase.
- El destino de un enlace se encuentra aunque el foco esté muy adentro.
- «Dónde estoy» no le pone a un campo la etiqueta de otro, y en un párrafo de Writer dice también el renglón.
- Al cambiar de pestaña con el foco en la barra de direcciones se dice siempre el título, también en una pestaña nueva.
- El lector reconoce a Firefox aunque le pregunte justo cuando se abre. Antes, a veces, no usaba sus ajustes en toda la sesión.
- Al recorrer una página de Firefox, las listas y los párrafos se separan siempre. A veces se leían pegados.
- Dos flechas rápidas en un programa lento dicen el último renglón.
- Las consultas canceladas devuelven su lugar, y un programa no puede quedar mudo por eso.
- El teclado propio respeta la segunda distribución en X11, y una tecla que pierde su liberación no corta la voz para siempre.
- Dos teclas del lector apretadas juntas se siguen por separado, y pasar una tecla deja pasar solo una.
- Daniela no guarda un silencio como si fuera una palabra, y un corte la frena entre oraciones.
- Bluetooth no se anuncia si el sonido ya volvió al cable.
- Las pruebas con programas reales comparan cada frase con su paso, su hora y el sonido grabado.
- Si se pierde el aviso de que se soltó una tecla, la orden siguiente se contesta. Antes podía cortar la voz y quedar muda.
- Al cambiar de teclado o de distribución, una tecla nunca se lee con el mapa anterior.
- Si la página cambia el enlace mientras el lector espera la voz, se dice el nuevo.
- Corregidos 228 hallazgos de las últimas lecturas, muchos en pruebas que podían aprobar sin comprobar nada.

## 1.08.10

- Los instaladores dejan todo como estaba si algo falla, y no tocan lo que no pusieron. También los de las voces.
- Ningún nombre ni texto de un campo privado se dice por el camino de una fila, un encabezado o una selección.
- No se pierden notificaciones breves, largas o que llegan con muchas otras.
- El foco se vuelve a preguntar si el programa tarda, y si no se puede leer, se dice.
- Una flecha siempre tiene respuesta: el texto, o «No disponible».
- En una tabla, la flecha hacia abajo sigue mientras se mantiene apretada. Un encabezado que no se pudo leer se avisa.
- El teclado propio no pierde la tecla que se aprieta justo cuando el lector lo toma.
- El lector sigue atendiendo las teclas mientras se vuelve a conectar con la sesión.
- Corregidos 122 hallazgos de las últimas lecturas, y las pruebas que podían aprobar sin comprobar nada.

## 1.08.09

- Leer todo no se saltea oraciones, no vuelve al principio si algo falla y avisa si la lectura se corta.
- Borrar rápido dice cada letra, y dos espacios seguidos en la terminal suenan los dos.
- La última respuesta no se pierde cuando la voz está ocupada, y un texto que no entra avisa que hay más.
- Alt+Tab en GNOME dice siempre la primera aplicación, y no se pierden notificaciones al abrirse algo.
- En Firefox se dicen siempre «página actual», los menús que abre un botón y los atajos de la página.
- Las tablas, los títulos y el botón predeterminado distinguen lo que no existe de lo que no contestó.
- Batería, hora de verano, barra de estado, historial de avisos y avisos urgentes corregidos.
- Corregidos 84 hallazgos de las últimas lecturas, también en los instaladores y en las pruebas.

## 1.08.08

- La terminal dice el espacio y la letra que se borra. Insert+Fin lee el renglón donde se escribe.
- Corregidos 30 hallazgos de las últimas lecturas: contraseñas, pausa con Control, avisos e instaladores.
- Los comentarios del código están en inglés.
- El repositorio queda ordenado para publicarse: README nuevo, sin notas internas ni datos personales.

## 1.08.07

- Control calla la voz, y Control otra vez sigue desde ahí.
- Se dicen las letras que un programa lento escribe tarde, y en orden si llegan juntas.
- El menú de Cinnamon habla en los programas ya visitados. El instalador acepta Linux Mint 27.
- `web-mode-notice` elige un tono, una palabra o nada al cambiar de modo en una página.

## 1.08.00 a 1.08.06

- Siete lecturas estrictas del código: contraseñas, silencios, textos vivos, teclado, voces e instaladores.
- Las barras de direcciones dicen cada letra, y las selecciones de un correo se leen con su texto.

## 1.07.00

- Daniela usa una placa Intel, dice los textos largos por oraciones y arranca antes.
- La velocidad se elige para todas las voces.

## 1.02.00 a 1.06.00

- Primer lector usable, páginas web, correo, VS Code, terminales, escritorios y RHVoice.

## 1.01.96

- Se leen importes con ARS, USD o EUR separados de la cantidad por espacios normales, NBSP o NNBSP.
- El separador se conserva antes del nombre de moneda; signos, centavos, diccionarios y tipos de contenido mantienen su contrato anterior.

## 1.01.95

- Se leen cantidades con los símbolos exactos m², m³, m/s y km/h, también decimales con coma y separadores admitidos.
- Se conservan la concordancia, los espacios y la prioridad de diccionarios y tipos de contenido del normalizador.

## 1.01.94

- Se leen cantidades decimales con coma y kg, g, km, m, cm o mm, contiguas o espaciadas.
- Se conservan el signo y todos los dígitos fraccionarios, incluidos los ceros; la unidad concuerda con la magnitud completa y los diccionarios mantienen su prioridad.

## 1.01.93

- Se puede elegir explícitamente durante la preparación una voz compatible de español latinoamericano o inglés americano del catálogo.
- La selección comprueba identidad, frecuencia y señal PCM antes de entregar el dueño; un error consume la preparación.
- La recuperación conserva la voz elegida y los ajustes confirmados, incluido volumen cero.

## 1.01.92

- Se pueden consultar los valores reales de velocidad, tono y volumen de eSpeak durante la preparación o entre síntesis.
- La instantánea conserva sus valores tras cambios y cierre; se distingue de los comandos validados y del estado confirmado de Rust.

## 1.01.91

- Se leen cantidades enteras con kg, g, km, m, cm y mm separadas por espacios normales, de no separación o de no separación estrechos.
- Se conserva el separador exacto, la prioridad de los diccionarios y el tratamiento ordinario de formatos fuera de alcance.

## 1.01.90

- El catálogo de voces permite consultar etiquetas de idioma exactas conservando orden, repeticiones y prioridad.
- Las coincidencias prestan los metadatos propietarios y siguen disponibles después del cierre del motor. La consulta no selecciona una voz.

## 1.01.89

- El proyecto y su generador de emojis usan Rust 1.100.0; el MSRV del workspace y de Clippy pasa a 1.100.
- Se adaptan cinco expresiones de pruebas y ejemplos a los diagnósticos nuevos de Clippy, conservando sus comprobaciones.
- El toolchain incluye el archivador LLVM requerido para comprobar los objetivos Linux desde la Mac.
- Se conserva el compilador original de las mediciones históricas.

## 1.01.88

- La recuperación de eSpeak comprueba señal antes de reanudar anuncios y falla con causa tipada si los datos recargados producen silencio.
- La comprobación usa ajustes temporales y conserva los confirmados del usuario, incluido volumen cero. Los fixtures distinguen las tres fases de PCM.

## 1.01.87

- La preparación de eSpeak descarta una muestra interna completa y rechaza PCM vacío, silencioso o fuera de límite antes de entregar el motor.
- Los fallos de esta guardia conservan causa tipada y se clasifican como errores de construcción; los cambios posteriores de datos siguen fuera de cobertura.
- Fixtures de fallos y deletreo distinguen preparación de anuncios. La duración del constructor se registra aparte del primer PCM con el backend calentado.

## 1.01.86

- Lectura de cantidades enteras con kg, g, km, m, cm y mm contiguos, con signos, apócope y concordancia.
- Se conserva prioridad de diccionarios, contextos explícitos, estilo dígitos y errores de escritura; f15.005 continúa parcial.

## 1.01.85

- Catálogo de voces eSpeak durante la preparación, con metadatos copiados y consulta reutilizable después de cerrar el motor. F10.001 sigue parcial.
- Filtro conservador para evitar segmentar palabras ordinarias sin candidatos de emoji; medición comparada guardada con salidas idénticas en tres casos.
- Tres incumplimientos heredados retirados sin excepciones nuevas.

## 1.01.84

- Lectura de emojis en español con nombres CLDR 49 y corpus Emoji 18.0 fijados, incluidos tonos, familias, banderas y teclas.
- Repetición de secuencias completas y conservación de candidatos desconocidos, diccionarios y direcciones.
- Generación offline y cotejo del recorrido compilado contra los XML originales en verificar; reducción de deuda del normalizador.

## 1.01.83

- Carga completa de diccionarios por claves configuradas, con límites y errores que identifican el archivo global o el índice del perfil.
- Selección explícita de índices preparados sin reservas durante el recorrido ensayado; candidatos de renovación separados de los datos vigentes.
- f15.018 continúa parcial: falta identidad de aplicación y conexión productiva de la normalización.

## 1.01.82

- Deletreo ordinario y alfabeto fonético OACI mediante una sola orden cancelable, sin perder letras por capacidad de cola.
- Catálogo validado y conservación de caracteres fuera del alfabeto; pruebas nativas y testigo de llamadas a eSpeak.
- Síntesis compartida extraída en módulos pequeños y reducción de deuda congelada.

## 1.01.81

- Consolidación del inventario de 229 puntos acreditados y del estado de reanudación.
- README y arquitectura actualizados al estándar global y a las mediciones controladas disponibles; el lector cotidiano sigue en desarrollo.

## 1.01.80

- Aprendizaje de teclas con captura confirmada, descripciones en español y conservación de los errores del corte.
- Base de señales de terminación confinada al hilo, con pruebas de liberación sobre teclado virtual propio; helper productivo pendiente.
- Comparación de latencia entre lectura directa y reinyección de dispositivos propios, con datos y validación independiente.

## 1.01.79

- Medición optimizada de orden de voz hasta primera muestra PCM no nula en el callback, con dos series independientes y datos crudos.
- Evaluación Sonic sobre la biblioteca real y conservación del rango de velocidad existente.
- Barreras de enlace/drenaje, controles de instrumentación y validación independiente de tiempos y percentiles. La métrica termina antes de queue_buffer y no representa salida audible.

## 1.01.78

- Motor XKB con mapa explícito, máscaras sin asumir Mod2 y compatibilidad de capitalización con biblioteca1.7.
- Reemplazo completo por generación y rechazo de estado viejo/ajeno sin mutar el mapa vigente.
- Sondas reales de grupos, reservas Rust y mapas us/es de GNOME privado. Distribución global activa aún pendiente.

## 1.01.77

- Comparación de eventos del monitor con la herramienta oficial de Orca en GNOME Wayland privado. Alcance: pulsación y liberación de a, código, símbolo y máscara; sin mapeo completo ni latencia.

## 1.01.76

- Detección pasiva de teclados y evaluación de alternativas EIS; ver decisión0030.

## 1.01.75

- Adopción incremental del estándar global en reemplazo de la skill de Rust, con topes, guías de cierre y trinquete de deuda.
- Verificación con resultado explícito para compuertas salteadas.
- Continuación del corte pasivo optativo, conservando la configuración apagada y los resultados de fallos parciales.

## 1.01.74

- Sincronización de estado evdev, regla de permisos opcional y diagnóstico del canal del proceso de captura.
- La regla se entrega sin instalar y el diagnóstico del canal no inicia captura.

El historial anterior se conserva en docs/coordinacion y docs/revisiones; este archivo no reconstruye retrospectivamente resultados no verificados.
