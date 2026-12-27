# 0069: la voz sale por los dos canales y el nodo se llama blindtext

## contexto

Con auriculares en la PC del usuario, la voz de blindtext se oía en un solo oído. El flujo de
salida declaraba un único puerto `MONO` (`audio.channels = 1`, posición `MONO`), y WirePlumber
engancha un flujo mono a un solo puerto del sumidero: `blindtext.prueba.salida:output_MONO` ->
`playback_FL`. El canal derecho quedaba mudo.

El nombre del nodo tampoco era el que corresponde: `node.name = blindtext.prueba.salida` arrastra
la palabra «prueba» desde los primeros bancos.

## decisión

- El flujo se crea con `ConfiguracionSalida::estereo`: dos canales, posiciones `FL` y `FR`. Es la
  infraestructura que ya existía para los bancos estéreo.
- El procesador del lector sigue trabajando en mono. El callback procesa los cuadros en un búfer
  fijo del propio receptor (`[f32; MAXIMO_CUADROS]`, 16 KiB, sin reservar) y copia cada muestra a
  los dos canales del búfer intercalado de PipeWire. La copia es de dos escrituras por cuadro; no
  hay mezcla ni reservas y el callback no bloquea.
- El nodo pasa a llamarse `blindtext` (`node.name`) y `application.name` también `blindtext`: es lo
  que ve el usuario en `pw-cli`, en la mezcladora de GNOME y en cualquier lista de flujos. Los
  guiones de prueba que buscaban el nombre viejo se actualizaron.

## evidencia

- En la vm, con la sesión aislada y WirePlumber: `pw-link -l` muestra
  `blindtext:output_FL -> blindtext.audio.nulo:playback_FL` y
  `blindtext:output_FR -> blindtext.audio.nulo:playback_FR`. Con el flujo mono había un solo
  `output_MONO` enganchado a `playback_FL`.
- La punta a punta estricta sigue pasando con Insert (17 frases) y con Bloq Mayús (19 frases).

## latencia: lo medido y lo que queda por confirmar

`scripts/pruebas-hablar-foco.sh` y `blindtext diagnostico latencia`, tres corridas mono contra
cinco estéreo en la vm: las etapas del camino audible dan lo mismo en las dos (`primer_pcm_escrito
→ primer_cuadro_entregado` p50 10,1-10,4 ms), y el p95 de punta a punta queda en 23-26 ms en las
dos. El p50 de punta a punta, en cambio, dio 12,6-13,2 ms en mono y 14,5-15,8 ms en estéreo, unos
2 ms más. No se pudo atribuir a la copia —las etapas que la copia toca no cambiaron— y la vm tiene
una dispersión de ±1 ms entre corridas iguales; las corridas de 200 eventos no terminaron en la vm.
Queda anotado como duda a cerrar con una medición larga en la PC del usuario, que es la que manda
para el hito 1.

## consecuencias

- La voz se oye en los dos oídos con cualquier sumidero estéreo.
- Si el sumidero fuera mono, PipeWire hace la mezcla de los dos canales; no hay caso especial.
- El usuario deja de ver `blindtext.prueba.salida` en las listas de flujos.
