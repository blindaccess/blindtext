# Posición de opciones y error al invalidar una entrada

Se ejecutaron tres escenarios en Debian 13 con un
bus AT-SPI aislado y un sumidero de audio nulo.

- `grupo-relacion` publica tres botones de opción con
  índice de padre desconocido. Los tres incluyen el
  conjunto completo de destinos `MiembroDe`. Se
  comprueba que el lector agrega «uno de tres»,
  «dos de tres» y «tres de tres» durante tres vueltas.
- `error-relacion` enfoca un control válido y emite
  `StateChanged:invalid-entry` 250 ms después. Se
  comprueba que se dice el error con una causa nueva
  antes de enfocar otro objeto. Los focos posteriores
  comprueban el error cuando el control ya es inválido.
- `relaciones` repite la prueba de etiqueta, descripción
  y mensaje de error al enfocar.

La posición usa el orden que la aplicación publica.
Solo se calcula con una lista única que contiene al
foco y cuyos destinos son opciones vigentes en el
espejo. Ante destinos desconocidos, lista incompleta
o más de 64 referencias sigue el cálculo habitual por
contenedor. La posición se comprobó con la aplicación sintética
que habla el protocolo AT-SPI.

## Repetición

Desde la raíz de las fuentes en Debian, con `binario`
y `salida` en rutas de la sesión.

```sh
for modo in grupo-relacion error-relacion relaciones; do
  flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
    scripts/banco-sintetico.sh --salida "$salida/$modo" \
    --binario "$binario" --escenario "$modo" --eventos 9 \
    --pausa-ms 1000 --jitter-ms 0
done
```

Anuncios de los tres escenarios.
Eventos del cambio de estado.

Una entrada GTK4 real confirmó la transición. Se
reutilizó el escenario de relaciones y se movió
`update_state(INVALID)` a un temporizador de 500 ms
después de enfocar «Archivo». La causa de foco dijo
«Archivo, texto». La causa siguiente dijo «valor
inválido» y «El archivo no puede estar vacío».
Anuncios de GTK4.
