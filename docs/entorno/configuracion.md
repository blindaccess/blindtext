# Configuración de blindtext

Esta guía es para usar el lector. El diseño está en la decisión 0062.

## Dónde está el archivo

Las preferencias van en un archivo de texto: `~/.config/blindtext/config.toml`.

Si tenés puesta la variable `XDG_CONFIG_HOME`, el archivo va en esa carpeta, dentro de `blindtext`.

Al principio el archivo no existe. Sin archivo, el lector usa los valores por omisión. No hace falta crearlo a mano: `blindtext config poner` lo crea.

## Los tres comandos

- `blindtext config lista` dice cada clave, qué valores admite y su valor por omisión.
- `blindtext config ver` dice dónde está el archivo y el valor de cada clave. También dice si el valor sale del archivo o es el de por omisión. Al final dice los problemas que tenga el archivo.
- `blindtext config poner CLAVE VALOR` cambia una clave. Revisa el valor antes de guardarlo. Si el valor no sirve, avisa y no cambia nada. El resto del archivo queda igual, con tus comentarios.

## Las claves

Cada clave tiene un nombre en inglés, que es el que dicen los comandos. Las que siguen tienen
además un nombre en español. En el archivo y en `config poner` sirven los dos.

- `pausa-maxima-ms` es `maximum-pause-ms`.
- `pausa-final-ms` es `final-pause-ms`.
- `eco` es `echo`.
- `voz` es `voice`.
- `velocidad` es `speech-rate`.
- `sangria` es `indentation`.
- `mayusculas` es `capitals`.
- `tecla-lector` es `screen-reader-key`.
- `formato-al-navegar` es `format-on-navigation`.
- `salida-terminal-adaptativa` es `adaptive-terminal-output`.
- `decir-todo-al-cargar-pagina` es `say-all-on-page-load`.

### voz

Es el motor que hace hablar al lector.

- `espeak` es la voz del sistema y la que responde antes. Es el valor por omisión.
- `daniela` es una voz neuronal argentina. Suena mucho más natural y tarda más en empezar.
- `mixta` usa eSpeak al navegar y Daniela al leer de corrido.
- `rhvoice` usa la voz Mateo.

Daniela y Mateo se instalan aparte: [Daniela](instalar-daniela.md) y
[Mateo](instalar-en-debian.md#mateo-con-rhvoice). Si la voz elegida no se puede cargar, el lector lo
avisa y habla con eSpeak.

### daniela-device

Es donde se calcula la voz Daniela: `cpu`, `openvino-cpu`, `openvino-gpu` u `openvino-npu`. Por
omisión es `cpu`, el procesador. El instalador de Daniela mide y elige el más rápido. Si el
dispositivo falla, Daniela sigue en el procesador.

Para usar una placa de video Intel, mirá
[los pasos](instalar-daniela.md#placa-de-video-intel).

### tecla-lector

Es la tecla que acompaña a los atajos del lector.

- `insert` es el valor por omisión.
- `bloqueo-mayusculas` sirve en las portátiles. El toque simple no cambia las mayúsculas.
- `ambas` acepta las dos.

### pausa-maxima-ms

Es la pausa más larga que deja la voz dentro de una frase, en milisegundos. Acorta la pausa de cada coma, por ejemplo entre el nombre, el rol y el estado. No toca las pausas cortas entre palabras.

Va de 10 a 2000. Por omisión es 60, el valor que elegiste de oído. Con 2000 queda la pausa natural de espeak.

### eco

Es lo que dice el lector cuando escribís en un campo de texto.

- `confirmado` dice cada carácter cuando la aplicación confirma que lo escribió. Es el valor por omisión.
- `inmediato` dice cada carácter apenas apretás la tecla.
- `palabra` dice la palabra anterior al escribir un separador confirmado, como un espacio o una coma.
- `oracion` dice la oración anterior al escribir un espacio después de punto, exclamación,
  interrogación o puntos suspensivos.
- `no` no dice nada al escribir.

En los campos de contraseña nunca hay eco.

### mayusculas

Es cómo se marca una letra mayúscula dicha sola.

- `nada` no la marca. Es el valor por omisión.
- `tono` da un tono corto antes de la letra.
- `palabra` dice «mayúscula».

### web-mode-notice

En una página web las teclas tienen dos usos. Para leer, las flechas recorren los renglones y una
letra salta de título en título. En un campo, van a la página. El lector cambia solo, por ejemplo al
llegar con Tab a un campo, y avisa:

- `tono` da un tono corto, distinto para cada uso. Es el valor por omisión.
- `palabra` dice «Modo foco» o «Modo navegación».
- `nada` no avisa.

### sangria

Indica si el lector dice los espacios y tabuladores al llegar a una línea
con las teclas de navegación. Por omisión vale `no`. Para activarla,
ejecutá `blindtext config poner sangria si` y reiniciá el lector.

Cuando una línea mezcla espacios y tabuladores, el lector dice cada
grupo en el orden en que aparece. La preferencia se aplica al navegar
por líneas. «Decir todo» lee el contenido corrido.

### formato-al-navegar

Para consultar el formato del carácter en el cursor, usá el modificador
del lector más F. El lector dice los atributos que informa la aplicación
entre fuente, tamaño, peso y estilo.

Para oír también los cambios de formato al mover el cursor, ejecutá
`blindtext config poner formato-al-navegar si` y reiniciá el lector.
Por omisión vale `no`. Al activarla, el primer tramo de cada campo fija
el formato de referencia. El lector habla cuando el formato cambia.

### programming-profile

Con `si`, el lector dice todos los signos y separa los identificadores en el editor de código. Por
omisión es `no`.

### salida-terminal-adaptativa

Junta la salida de la terminal según el ritmo con que llega. Si la voz queda atrás, prefiere lo más
reciente. Por omisión es `si`.

### decir-todo-al-cargar-pagina

Con `si`, el lector lee la página web entera al cargarla. Por omisión es `no`.

### pausa-final-ms

Es el silencio que queda al final de cada frase, en milisegundos. Separa una frase de la siguiente cuando el lector dice dos seguidas.

Va de 0 a 2000. Por omisión es 0.

### velocidad

Es la velocidad de la voz, en palabras por minuto.

Va de 80 a 450. Por omisión es 175, la velocidad propia de eSpeak. En la escucha del 24 de
diciembre se entendió hasta 375.

Vale para todas las voces. Daniela y RHVoice no se miden en palabras por minuto, así que cambian en
la misma proporción: con 350 hablan al doble de su velocidad.

- Daniela acelera una parte con su modelo y el resto acortando el audio. Para acortarlo usa la
  biblioteca Rubber Band, que agrega el instalador del lector. Sin ella, acelera menos de lo pedido.
- RHVoice va de la mitad al doble de su velocidad, así que no pasa de 350.

Si arrancás el lector con `--velocidad-daniela` o `--duracion-daniela`, esas opciones mandan para
Daniela.

```sh
blindtext config poner velocidad 300
```

### output-awake

Indica si la salida de sonido sigue encendida cuando no hay voz.

- `always` la deja siempre encendida, así la primera palabra no espera. Es el valor por omisión.
- `plugged-in` la deja descansar solo con batería. Sirve para una portátil.
- `never` la deja descansar también con el equipo enchufado.

La salida descansa tras diez segundos de silencio y despierta con la tecla siguiente. Tenerla
encendida gasta unos 0,3 vatios. Si con `plugged-in` o `never` se pierde el comienzo de las frases,
esa placa tarda en despertar: volvé a `always`.

## Cómo cambiar la pausa

Para una pausa de 80 milisegundos:

```sh
blindtext config poner pausa-maxima-ms 80
```

El lector contesta: «Guardado: maximum-pause-ms vale 80.» Después te recuerda que reinicies el servicio.

Para volver al valor elegido:

```sh
blindtext config poner pausa-maxima-ms 60
```

## Reiniciar el servicio

El lector lee el archivo al arrancar y cuando se recarga el servicio. Después de cambiar una clave,
reiniciá el servicio:

```sh
systemctl --user restart blindtext
```

El lector se calla un momento y vuelve a decir «Lector activo.» En unos 300 milisegundos ya está hablando.

`systemctl --user reload blindtext` también aplica los cambios.

## Si el archivo tiene un error

Un error en el archivo no apaga el lector. Pasa esto:

- Si el archivo está mal escrito, el lector usa todos los valores por omisión.
- Si una clave no existe, el lector la ignora.
- Si un valor no sirve, esa clave queda por omisión y las demás se usan.

En esos casos, al arrancar, el lector dice: «Lector activo. La configuración tiene errores: revisala con blindtext config ver.»

`blindtext config ver` dice cuál es el problema. Si es un error de formato, dice también en qué línea está.

Si el archivo está mal escrito, `config poner` no lo toca. Corregilo con un editor o borralo.

## Archivo de ejemplo

```toml
# mis preferencias de blindtext
pausa-maxima-ms = 80
eco = "inmediato"
```

Los números van sin comillas. Los modos de eco van entre comillas.

## La línea de comandos manda

Cuatro claves tienen también una opción con el mismo nombre: `--voz`, `--eco`, `--pausa-maxima-ms` y `--pausa-final-ms`. Si arrancás el lector con una opción, esa opción manda sobre el archivo.

El servicio arranca sin esas opciones, así que usa el archivo. Si agregás una opción en la línea `ExecStart` de `~/.config/systemd/user/blindtext.service`, esa opción gana. `blindtext config ver` no la ve.
