# servicio, reinicio y prueba de punta a punta (f11.019 a f11.021)

fecha: 2026-11-18. máquina: vm `blindtext@vm` (debian 13.7, kernel 6.12.113, qemu con e-cores y nice 19). sesión GNOME 48.7 headless con audio nulo, pipewire 1.6.11 y at-spi 2.62 en prefijo. binario release. la sesión de audio y el teclado virtual son los de `scripts/audio-nulo.sh` y `scripts/teclado-virtual-gnome.py`; el sumidero lo graba `scripts/grabador-sumidero.py`.

## la unidad

`datos/systemd/blindtext.service`, instalada con `scripts/instalar-servicio.sh`.

- `Type=exec`: el lector todavía no avisa con `sd_notify`; systemd lo considera arrancado cuando el exec termina. cuando el lector avise «listo para hablar» pasa a `notify`.
- `Restart=always` con `RestartSec=0.1`: un lector de pantalla no puede quedarse muerto. `StartLimitIntervalSec=0` saca el límite por omisión (5 arranques en 10 s), que justo corta un bucle de fallos y deja al usuario sin lector.
- `RestartPreventExitStatus=0`: lector+Q sale con 0 y no se revive; es una salida pedida.
- `PartOf=graphical-session.target` y `WantedBy=graphical-session.target`: el lector vive lo que vive la sesión gráfica.
- la afinidad, la porción de CPU y el tiempo real los pide el lector por su cuenta al arrancar (decisión 0056); la unidad no fija `Nice` ni política de planificación para no pelear con eso.
- `ExecStart` no lleva `--compatibilidad orca`: para convivir con otro lector, se agrega a mano en la unidad instalada (decisión d08), con el comentario que la propia unidad trae.

`scripts/instalar-servicio.sh` copia el binario a `~/.local/bin/blindtext` y la unidad a `~/.config/systemd/user/blindtext.service`, recarga el gestor y deja el servicio habilitado y andando. no toca nada fuera de la cuenta del usuario ni pide contraseña; `--desinstalar` lo revierte.

## reinicio medido (f11.020)

`scripts/medir-reinicio.sh`, igual que la unidad instalada, con el entorno del gestor apuntado a la sesión privada. se mide de la muerte del proceso —la salida que informa systemd, `ExecMainExitTimestampMonotonic`— al primer tramo con señal del saludo «Lector activo.» en el sumidero.

- SIGKILL, 12 repeticiones: p50 298 ms, p95 344 ms, máximo 347 ms.
- pánico provocado (`BLINDTEXT_PANICO_PRUEBA` nombra un archivo que el lector consume después del saludo; sin la variable no pasa nada), 2 repeticiones: 269 ms y 274 ms.
- el objetivo de f11.020 era p95 menor a 1 s: se cumple con margen en los dos casos.

de los ~300 ms, 100 ms son el `RestartSec`; el resto es el arranque del lector hasta el saludo y el retardo del sumidero, que esta medición externa no separa. el pánico da lo mismo que el SIGKILL: systemd no distingue el motivo de la muerte.

capturas: al detener el servicio, el teclado virtual manda una flecha sola y la app de prueba la recibe (`capturas_soltadas=si`, cursores antes 0, después 1). es la comprobación de f08.026 en el camino del servicio, no solo del cierre por atajo.

## prueba de punta a punta (f11.021)

`scripts/pruebas-extremo-a-extremo.sh`, documentada en `docs/entorno/prueba-extremo-a-extremo.md`. corre el recorrido fijo —ventana, campo de texto con decir todo y su corte, dónde estoy en el campo, la lista y la casilla, salir— contra el lector real y compara lo dicho, normalizado, contra `docs/pruebas/extremo-a-extremo-lector.esperado`. el registro de lo dicho se prende con `BLINDTEXT_REGISTRAR_DICHOS`, apagado en el lector de todos los días.

- corrida: 18 frases, coincide con el esperado. el recorrido dice la ventana con el campo («Texto de prueba, ventana. texto»), las seis líneas de decir todo con su «en blanco», el dónde estoy del campo («…, editable, varias líneas»), el foco y el dónde estoy de la lista («seleccionado, uno de cuatro»), la casilla («no marcada») y el cierre («Lector cerrado.»). después del cierre, la flecha sola vuelve a llegar a la app.
- el `Main stage, ventana` que gnome-shell anuncia al arrancar la sesión se descarta al normalizar: es foco del escritorio, no del lector.
- no va en `scripts/verificar.sh` porque necesita escritorio; queda como compuerta manual antes de integrar cambios del lector.

## límites

- la vm tiene `systemd --user` andando pero en estado degradado; las pruebas apuntan el entorno del gestor a la sesión privada con `systemctl --user set-environment` (XDG_RUNTIME_DIR, bus, wayland, prefijos y PATH) y no tocan la configuración del sistema. el `RestartPreventExitStatus=0` y las dependencias de la sesión no se pudieron probar en un login real: quedan para cuando se instale en una máquina de uso diario.
- el reinicio se midió con la unidad instalada a mano por el guion, no por `scripts/instalar-servicio.sh` completo; el guion hace lo mismo y agrega `enable --now`.
- el pánico de prueba es una llave de medición: solo dispara si la variable de entorno nombra un archivo existente, que se consume en el mismo acto. no hay forma de que lo active un archivo que no haya dejado quien mide.
