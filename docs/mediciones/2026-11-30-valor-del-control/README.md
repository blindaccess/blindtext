# Valores del control enfocado en GTK3 y GTK4

Dos sesiones GNOME Wayland descartables en Debian, una por toolkit.
El banco mueve un deslizador enfocado a 12,75, 37,5 y 81,25. Entre los dos
últimos cambios vuelve a 37,5 después de pasar por 45 en la misma vuelta
de la aplicación. También actualiza una barra de progreso sin foco y
mueve el deslizador a 25 después de enfocar un botón.

- GTK 3.24.49 emitió `PropertyChange:accessible-value` con variante
  `int32 0`. `Value.CurrentValue` devolvió dobles con los valores
  del deslizador y devolvió 0,5 para la barra de progreso.
- GTK 4.18.6 emitió variantes `double` para el deslizador. En la ráfaga,
  la señal de 45 llegó cuando `CurrentValue` ya devolvía 37,5. El paso de
  la barra de progreso GTK4 no produjo esa señal en esta corrida.
- Las dos sesiones con el lector real y eSpeak registraron exactamente
  «12,75», «37,5» y «81,25», en ese orden. El sumidero de PipeWire
  registró audio en esos tres pasos. La repetición de 37,5, el progreso
  sin foco y el cambio a 25 quedaron en silencio en las ventanas medidas.
- La prueba del decodificador cubre cero, un decimal negativo,
  infinito, NaN y una variante de otro tipo.

La prueba acredita el comportamiento del valor enfocado dentro de
f18.001. El punto completo sigue abierto por los otros cambios de
propiedad del foco. La regla está en la
[decisión 0084](../../decisiones/0084-valor-del-control-enfocado.md).

## Reproducción

```sh
cargo build --locked --release --bin blindtext
for gtk in 3 4; do
  flock -o "$HOME/verificar.cerrojo" scripts/medir-texto.sh \
    --modo "valor-gtk$gtk" --salida "/tmp/valor-gtk$gtk"
done
python3 docs/mediciones/2026-11-30-valor-del-control/comprobar.py \
  /tmp/valor-gtk3 /tmp/valor-gtk4
```

El cotejo usa la firma y el valor de las señales y respuestas, el
registro de frases aceptadas y los tramos PCM capturados durante los
primeros 900 ms de cada paso. El cierre por atajo va después de la
última ventana de medición.
