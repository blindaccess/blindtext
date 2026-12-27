# Revisión plana por palabras en Debian

Medición parcial de `f20.040` sobre BlindText 1.03.10 (`42f26b77`,
compilación optimizada) y Orca 51.1 con eSpeak NG. La VM 201 tenía 4
núcleos, límite de 2 CPU y afinidad 0–7. Se usó el sumidero nulo de
PipeWire y el mismo texto largo en los dos lectores. Versiones.

En GTK3, con Insert, el p50 y el p95 de tecla a primer PCM fueron
13,27 y 21,93 ms con BlindText, y 92,15 y 130,23 ms con Orca, sobre 12
palabras por serie. Con Bloq Mayús, BlindText midió 12,79 y 19,69 ms
en 11 palabras. Se descartó la primera por solaparse con la apertura.

- GTK3 con Insert, BlindText · GTK3 con Insert, Orca
- GTK3 con Bloq Mayús, BlindText

Con Bloq Mayús, Orca hizo eco de `P` y `L` y anunció los cambios de
mayúsculas. En Firefox ESR, BlindText recibió el foco en el campo
editable y anunció que no había texto visible para revisar.
Orca con Bloq Mayús · BlindText en Firefox.

El guion
recibe la raíz compilada, el directorio de salida, el perfil de tecla,
el lector (`blindtext` u `orca`) y la aplicación (`gtk` o `firefox`).

El guion pasó las ocho compuertas y 2151 pruebas en Debian.
Manifiesto.

## Firefox ESR (12 de diciembre, tarde)

Misma configuración de la VM (4 núcleos, límite de 2 CPU, afinidad
0–7), compilación optimizada de la rama `codex` con la revisión sin
geometría (`168c4dc9`), Firefox ESR 153.9 y Orca 51.1.

- BlindText con Insert: p50 13,00 ms y p95 22,47 ms en 12 palabras.
  Datos · Dichos.
- BlindText con Bloq Mayús: p50 15,68 ms y p95 18,13 ms en 11 palabras.
  Datos · Dichos.
- Orca con Insert, dos series: p50 996,72 y 1016,09 ms; p95 1425,46 y
  1303,78 ms, en 10 y 9 palabras. En cada serie dos o tres palabras no
  sonaron antes de la tecla siguiente, y en otra corrida la palabra 12
  salió de la línea («extensa», del título). Coincide con lo que se
  sabía: Orca recorre el árbol entero en cada paso.
  Serie 1 · Serie 2.
- Orca con Bloq Mayús, arreglado: en la sesión privada no hay dconf, y
  los `gsettings set` no le llegaban a Orca, que quedaba con el teclado
  de escritorio e Insert. Con `GSETTINGS_BACKEND=keyfile` los dos
  comparten los ajustes. En GTK3: p50 96,89 ms y p95 136,88 ms en 12
  palabras. En Firefox: p50 974,68 ms y p95 1014,57 ms en 9 palabras,
  con dos sin audio y la última fuera de la línea.
  GTK3 · Firefox.

El guion ahora mide solo las palabras dichas en orden desde la primera,
espera el audio hasta la tecla siguiente (tope de tres segundos), cuenta
aparte las palabras sin audio y pide al menos ocho medidas.
