# audio nulo aislado

`scripts/audio-null.sh` inicia un daemon PipeWire privado para una prueba, crea el nodo `blindtext.audio.nulo` como sumidero nulo estéreo y ejecuta el comando indicado, que es obligatorio. `--ayuda` muestra la sintaxis.

no hay modo interactivo. el lanzador corre el grupo de procesos con `setsid` y en segundo plano, y una shell en esas condiciones nace sin terminal y con la entrada en `/dev/null`, así que se cerraba sola.

```sh
scripts/audio-null.sh -- mi-prueba --opcion valor
```

el lanzador requiere linux, `pipewire`, `pw-cli`, `pw-dump`, `python3`, `dbus-run-session`, `setsid`, `/bin/kill` y las utilidades POSIX usadas por `scripts/lib/session-isolated.sh`. el proceso de prueba recibe `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` y `XDG_STATE_HOME` privados, además de un bus D-Bus temporal. no cambia `HOME`: las aplicaciones aún podrían leer configuración que esté allí, por lo que esta separación aísla los directorios XDG y los servicios de sesión, pero no vuelve hermética cualquier aplicación.

el lanzador arranca `pipewire` directamente dentro del grupo de procesos de la sesión temporal. no contacta con el daemon PipeWire del usuario, no invoca unidades systemd y no cambia el sumidero predeterminado. al salir, el helper envía TERM al grupo propio, espera un plazo acotado y usa KILL solo si ese grupo sigue activo. el directorio temporal, incluido el runtime socket, se elimina después.

la creación usa la interfaz documentada `pw-cli create-node adapter` con `factory.name=support.null-audio-sink`, `media.class=Audio/Sink`, `node.name` fijo y `audio.position=[ FL FR ]`. se establece `object.linger=true` porque el objeto creado por el cliente `pw-cli` debe persistir después de que ese cliente termine; el daemon está confinado al grupo y runtime privados, así que su apagado elimina el objeto persistente. la comprobación lee la salida JSON de `pw-dump` con Python y busca un objeto Node cuyos `node.name` y `media.class` coincidan; no presupone un id de objeto.

referencias primarias consultadas el 1 de noviembre de 2026:

- [manual oficial de `pw-cli`](https://pipewire.pages.freedesktop.org/pipewire/page_man_pw-cli_1.html), para `create-node`.
- [manual oficial de `pw-dump`](https://pipewire.pages.freedesktop.org/pipewire/page_man_pw-dump_1.html), para el volcado JSON de objetos.
- [configuración de ejemplo oficial de PipeWire](https://github.com/PipeWire/pipewire/blob/master/src/daemon/pipewire.conf.in), para la fábrica `support.null-audio-sink`.
- [referencia oficial de propiedades](https://pipewire.pages.freedesktop.org/pipewire/page_man_pipewire-props_7.html), para `object.linger` y `node.name`.

## validación

en macOS se puede ejecutar `sh scripts/null-audio-tests.sh`; el fixture sustituye `uname`, `setsid`, D-Bus y las herramientas PipeWire, por lo que valida el flujo y el reconocimiento JSON, pero no comprueba un daemon real ni el aislamiento de grupos de linux.

pendiente de ejecución real en linux por raíz: instalar PipeWire y las dependencias indicadas, ejecutar `sh scripts/null-audio-tests.sh` y luego `scripts/audio-null.sh -- python3 -c 'import json,subprocess; objects=json.loads(subprocess.check_output(["pw-dump"])); print(any(o.get("type", "").startswith("PipeWire:Interface:Node") and o.get("info", {}).get("props", {}).get("node.name") == "blindtext.audio.nulo" and o.get("info", {}).get("props", {}).get("media.class") == "Audio/Sink" for o in objects))'`. el resultado debe ser `True`. comprobar también la terminación con Ctrl+C y que desaparezcan el directorio `blindtext-sesion-audio.*` y el grupo privado, sin enviar señales a procesos por nombre.
