# Relaciones de control en Dónde estoy

El banco ejecuta el lector en Debian con un proveedor
AT-SPI y un bus privados. El proveedor publica un
control «Ajustar volumen», un destino «Nivel» y un
botón independiente. Se consulta «Dónde estoy» sobre
los tres focos con el atajo existente.

En el caso positivo, el lector agrega «controla Nivel»
al informe de «Ajustar volumen» y «controlado por
Ajustar volumen» al informe de «Nivel». El foco
automático se anuncia sin las relaciones.

Dos controles negativos cubren un destino ausente y
un cambio de nombre sin texto que marca obsoleto el
nombre del destino. En ambos casos se omite «controla
Nivel». El vínculo inverso sigue disponible porque
el nombre de «Ajustar volumen» está vigente. El
comando usa relaciones y nombres vigentes del espejo.

## Repetición en Debian

Con `binario` y `salida` en rutas de prueba, ejecutar
desde la raíz del proyecto.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  scripts/medir-texto.sh --salida "$salida" --comando hablar-foco \
  --modo control-relacion --binario "$binario" --tecla-lector insert --voz espeak
```

Repetir por separado con `BLINDTEXT_CONTROL_RELACION_AUSENTE=1`
y `BLINDTEXT_CONTROL_NOMBRE_OBSOLETO=1`.

Anuncios de los tres casos.
