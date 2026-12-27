# paridad con orca en el recorrido de punta a punta (f11.022)

fecha: 2026-11-19 y 2026-11-20. máquina: vm `blindtext@vm` (debian 13.7, gnome 48.7 headless con monitor virtual, audio nulo, teclado virtual). orca 51.1, instalado en `~/.local/opt/blindtext`. blindtext release, versión 1.02.20. el recorrido es el mismo de `scripts/pruebas-extremo-a-extremo.sh`: al abrir la ventana, decir todo en el campo de texto y cortarlo con una flecha, dónde estoy en el campo, la lista y la casilla, y salir.

## qué usa cada lado

- orca: su propio debug (`--debug-file`). cada presentación deja una línea `SPEECH OUTPUT: '<texto>'`, que es el texto que el presentador de voz manda al sintetizador. es el mismo dato que grabaría `output_recorder.py`, sin su ceremonia.
- blindtext: `BLINDTEXT_REGISTRAR_DICHOS`, que vuelca la bitácora al cerrar (ver `docs/entorno/prueba-extremo-a-extremo.md`).
- el conductor suma el modo `atajos-orca` con las teclas del perfil de escritorio de orca y los mismos nombres de paso que el modo `atajos`, para poder alinear las dos corridas.

## por qué no se usa `output_recorder.py`

`output_recorder.py` está en la vm, en `~/.local/opt/blindtext/lib/python3/dist-packages/orca/output_recorder.py`, dentro del orca instalado. se enciende con el comando de prueba `SetLogFileForTesting` del servicio `org.gnome.Orca1.Service` en `/org/gnome/Orca1/Service/SpeechPresenter`, y ese comando exige lanzar orca con `ORCA_TEST_RPC_SECRET`. el problema es que con ese secreto orca 51.1 fuerza la fábrica de voz de prueba (`speech_manager.get_speech_server_factory` devuelve `tests.integration_tests.harness.dummy_speech_server`), que no está instalada en el prefijo: el import falla con `ModuleNotFoundError` y orca no presenta nada. en la corrida del 2026-11-19 el jsonl quedó con una sola marca (`{"kind": "interrupt"}`) y ninguna voz.

también quedó anotado, por si alguien vuelve al grabador: el servicio de orca usa pydbus y no contesta a `busctl` (la llamada se cuelga); con `gdbus` responde. aun así, sin presentaciones no hay nada que grabar.

## teclas de cada uno

- orca, perfil de escritorio: decir todo es `KP_Add` sin modificador; dónde estoy es `KP_Enter` sin modificador; salir es Insert+Q. en esta sesión esas dos capturas sin modificador no se registran (ver más abajo), así que la corrida usa la distribución de portátil con Insert como modificador: decir todo es Insert+punto y coma, dónde estoy es Insert+Enter; salir sigue siendo Insert+Q.
- blindtext: lector (Insert)+flecha abajo, lector+Tab y lector+Q.

## por qué orca se quedaba callado: el arranque, punto por punto

la medición de f01.037 (`scripts/medir-hito1.sh`, vía `scripts/medir-series-externo-foco.sh` y `scripts/medir-externo-foco.sh`) sí hizo presentar a orca en la misma vm. comparación de los dos arranques (el del guion de f01.037 y el que tenía `comparar-con-orca.sh`):

- variables de entorno: los dos ponen `XDG_CURRENT_DESKTOP=GNOME`, `GDK_BACKEND=wayland`, sacan `DISPLAY`, crean `$XDG_RUNTIME_DIR/gtk` y encienden `org.gnome.desktop.interface toolkit-accessibility`. ninguno pone `AT_SPI_BUS_ADDRESS` ni `GTK_A11Y` (eso solo lo usa `scripts/banco-sintetico.sh`, que habla con un bus falso). acá no había diferencia.
- **speech-dispatcher**: `medir-externo-foco.sh` levanta un speech-dispatcher privado — copia `/etc/speech-dispatcher/speechd.conf`, le agrega `AudioOutputMethod "pipewire"` y `DefaultModule espeak-ng`, y lo arranca con socket propio en `$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock` antes de lanzar orca. `comparar-con-orca.sh` no lo hacía. **era la diferencia grande.**
- **cómo se lanza orca**: `medir-externo-foco.sh` lo lanza como `python3 $prefijo/bin/orca` con `PYTHONPATH` a los `dist-packages` del prefijo y `GI_TYPELIB_PATH` a `lib/girepository-1.0`; el mío ejecutaba `$prefijo/bin/orca` directo y sin `--replace`. el mío igual cargaba (escribía su debug), pero el arranque del otro es el probado.
- **cuándo está listo**: el arnés de f01.037 espera a que el saludo de orca abra un nodo `Stream/Output/Audio` en pipewire (plazo 30 s) y después duerme 6 s; el mío dormía 6 s fijos, sin verificar que orca hubiera llegado a hablar.
- orden de arranque: en los dos orca arranca antes que la app y el teclado virtual se abre antes que los dos. no había diferencia.
- `org.gnome.Orca.KeyboardMonitor`: en las dos corridas lo reclama el propio orca; no queda un blindtext vivo de una corrida anterior (el guion arranca la sesión privada de cero y el lector de blindtext se lanza en la segunda mitad, después de matar a orca).
- accesibilidad de la app GTK: la misma, `toolkit-accessibility` encendido en la sesión; en la misma corrida blindtext leyó la app entera.

con el arranque alineado (speech-dispatcher privado, `PYTHONPATH`/`GI_TYPELIB_PATH` y espera del nodo de audio), orca presentó el recorrido. la corrida del 2026-11-19 que había quedado sin voz fue con el arranque viejo: su registro de eventos no recibió **ningún** evento en la ventana del recorrido (cero líneas `EVENT MANAGER`), y con el arranque nuevo sí.

### las teclas sin modificador no se capturan; la distribución de portátil sí

con el perfil de escritorio, decir todo es `KP_Add` sin modificador y dónde estoy es `KP_Enter` sin modificador. en la sesión headless esas capturas fallan: el debug de orca deja 208 líneas `KEYBINDINGS: AT-SPI returned grab id 0` y las teclas llegan a la app (el eco de orca dice `+` y `enter`). los comandos **no corren**: no aparecen las líneas `SAY ALL PRESENTER: say_all` ni `WHERE AM I PRESENTER: where_am_i_basic`.

la corrida final usa la distribución de portátil con Insert como modificador, escrita solo en el dconf privado de la sesión: decir todo es Insert + punto y coma y dónde estoy es Insert + Enter, capturas con modificador como la de salir. el comando `dconf` no existe en la vm; el ajuste se escribe con `gsettings` y el esquema del prefijo, en la ruta `/org/gnome/orca/default/keybindings/`. la configuración de la cuenta no se toca.

que los comandos corrieron se ve en el debug: `COMMAND MANAGER: Keyboard layout set to laptop`, una línea `SAY ALL PRESENTER: say_all` y tres `WHERE AM I PRESENTER: where_am_i_basic` (el campo, la lista y la casilla).

## resultado (corrida del 2026-11-20, distribución de portátil)

recorrido completo en la vm, con el teclado virtual funcionando y las teclas llegando a la app (el cursor del campo se movió con la flecha de corte). orca presentó 29 frases; blindtext dijo 18.

### lo que dijo orca, en orden

- arranque: `Screen reader on.`
- ventana: `Texto de prueba`.
- pasos previos al recorrido: `escape`, `left alt` (ecos de teclas de la preparación) y `text` (el campo de texto al enfocarse).
- decir todo (Insert + punto y coma): `linea uno`; el eco del modificador (`insert`) y, al final del recorrido, `linea tres`.
- dónde estoy en el campo (Insert + Enter): `insert` (eco del modificador) y `text`.
- recorrido con Tab: `tab`, `text`, `tab`, `List with 3 items`, `primera`, `insert`, `primera list item` (dónde estoy en la fila), `tab`, `segunda`, `tab`, `tercera`, `tab`, `Recordar check box not checked`, `insert`, `Recordar check box not checked` (dónde estoy en la casilla), `tab`, `text`.
- salida: `insert` y `Screen reader off.`

### lo que dijo blindtext, en orden

- ventana: `Texto de prueba, ventana. texto`.
- decir todo: `linea uno`, `linea tres`, `linea de relleno uno`, `linea de relleno dos`, `linea de relleno tres`, `en blanco`.
- dónde estoy en el campo: `Texto de prueba, ventana. texto, editable, varias líneas`.
- recorrido con Tab: `texto`, `lista. primera, elemento de lista`, `segunda, elemento de lista`, `tercera, elemento de lista`, `Recordar, casilla de verificación`, `texto`.
- dónde estoy en la lista: `Texto de prueba, ventana. lista. primera, elemento de lista, seleccionado, uno de tres`.
- dónde estoy en la casilla: `Texto de prueba, ventana. Recordar, casilla de verificación, no marcada`.
- salida: `Lector cerrado.`

## diferencias que importan

salen solo de los pasos donde los dos lectores ejecutaron el mismo comando: decir todo, dónde estoy en el campo, en la fila y en la casilla, el foco al recorrer con Tab y el arranque y el cierre.

Lo que orca da y blindtext no:

- **eco de todas las teclas**: orca dice `tab`, `insert` (el modificador) y hasta `escape` y `left alt`. blindtext solo nombra los caracteres que se escriben. es la diferencia más audible del recorrido: con orca cada tecla suena dos veces en los atajos (el modificador y la tecla); con blindtext no suena ninguna.
- **cantidad de elementos de una lista**: al entrar, orca anuncia el contenedor con la cantidad (`List with 3 items`); blindtext dice el rol (`lista.`) sin la cantidad. la posición existe en blindtext pero dentro del dónde estoy (`uno de tres`).

Lo que blindtext da y orca no, con el mismo comando:

- **dónde estoy con contexto**: orca responde solo el rol y el estado —`text` en el campo, `primera list item` en la fila, `Recordar check box not checked` en la casilla—; blindtext agrega ventana, ancestros, nombre, rol, selección y posición (`Texto de prueba, ventana. lista. primera, elemento de lista, seleccionado, uno de tres`). si sobra información, sobra en blindtext; si falta, falta en orca.
- **la ventana con rol**: orca dijo el título solo (`Texto de prueba`); blindtext dice `Texto de prueba, ventana` y sigue con el objeto enfocado.
- **foco con rodeo**: el foco de una fila en blindtext lleva el contexto (`lista. primera, elemento de lista`); en orca es solo el nombre (`primera`).

Diferencias que no se pueden atribuir al comando (dichas como son):

- **decir todo**: orca empezó por `linea uno` y, después del corte con la flecha, todavía entregó `linea tres` al final del recorrido; blindtext leyó las seis líneas, con `en blanco`, y cortó en el acto (f11.015). no es una comparación limpia de comportamiento: la voz de orca (espeak en inglés por speech-dispatcher) lee más despacio que la de blindtext (es-419), así que en la misma ventana de 3,5 s cada uno llegó a distinto punto del texto. queda medido que el corte de orca no frena su cola (una línea vieja salió después de varios pasos) y el de blindtext sí.

Lo que dicen igual, con otras palabras:

- estado de la casilla: `Recordar check box not checked` contra `Recordar, casilla de verificación, no marcada`.
- arranque y cierre: `Screen reader on.` / `Screen reader off.` contra `Lector activo` / `Lector cerrado.`.

## aprender del entorno (para las próximas corridas)

- con el secreto de pruebas (`ORCA_TEST_RPC_SECRET`) orca no presenta: fuerza una fábrica de voz de prueba que no está instalada. el oráculo de la comparación es el debug, no `output_recorder.py`.
- sin speech-dispatcher privado, orca tampoco presenta. hay que levantar el demonio con su socket, como `medir-externo-foco.sh`, antes de lanzarlo.
- las teclas sin modificador de orca (`KP_Add`, `KP_Enter`) no consiguen captura en la sesión headless: la a11y devuelve `grab id 0` y el comando no corre. con la distribución de portátil y Insert como modificador sí. `dconf` no está instalado en la vm; el ajuste va con `gsettings` y el esquema del prefijo, en `/org/gnome/orca/default/keybindings/`.
- los speech-dispatcher de las sesiones pueden quedar huérfanos y retener el `flock` del cerrojo (heredan el descriptor): después de cada corrida conviene mirar `fuser -v ~/verificar.cerrojo` y matar los propios por pid.
- la sesión de RemoteDesktop de mutter falla seguido en headless: `org.gnome.Shell.Screencast` vence a los 120 s y el teclado virtual no abre. el guion espera 60 s después de `wayland-0`, mata al teclado con `TERM` y después `KILL` (el pedido al portal puede quedar bloqueado en una llamada que no atiende `TERM`) y reintenta cuatro veces.
- orca tampoco muere con `TERM`: `kill -TERM; wait` se cuelga. el guion pasa a `TERM`, un segundo y `KILL`, y recién después espera. una corrida se perdió así (23 minutos colgada con orca y la app vivos).
- el cerrojo de la vm no es reentrante: el guion toma `flock ~/verificar.cerrojo` por su cuenta; no lo envuelvas en otro, y lanzalo con un `timeout` largo (por ejemplo 2400 s) para que la cola no lo corte.

## cómo se corre

en la vm, en la copia sincronizada y con el binario release compilado:

- `scripts/comparar-con-orca.sh --salida ~/pruebas-extremo/paridad`
- el informe queda en `~/pruebas-extremo/paridad.comparacion.txt`; el crudo, en `paridad.orca.debug` (las líneas `SPEECH OUTPUT`) y `paridad.dichos`.
