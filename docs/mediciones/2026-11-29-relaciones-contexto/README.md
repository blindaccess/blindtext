# Ayuda, detalles y ventanas en Dónde estoy

El proveedor usa el bus AT-SPI privado de Debian.
Publica orígenes y destinos con nombres distintos.
El guion enfoca cada origen y llama «Dónde estoy»
mediante el atajo existente.

Los anuncios de ayuda emergente, descripción,
detalles y error identifican sus destinos. «Tiene
detalles en» indica dónde están los detalles y
«aporta detalles a» identifica a qué objeto se
aplican. El mensaje de error informa su relación
sin hacer ninguna afirmación sobre la validez
actual de la entrada.

El banco de ventanas distingue subventana, objeto
incrustado, contenido anfitrión, objeto emergente y
ventana principal. Ante una relación extendida solo
informa que la aplicación declaró el vínculo y
nombra el destino. La aplicación define su significado.

Los controles negativos apuntan un vínculo a una
ruta inexistente. El vínculo se omite y las demás
relaciones mantienen sus anuncios. Solo se presenta
el primer nombre vigente por cada tipo, en el orden
del catálogo. No se agregan consultas al foco.

## Repetición en Debian

```sh
for familia in auxiliares ventanas; do
  BLINDTEXT_CONTEXTO_RELACIONES=$familia flock -o "$HOME/verificar.cerrojo" \
    nice -n19 ionice -c3 scripts/medir-texto.sh --salida "$salida-$familia" \
    --comando hablar-foco --modo control-relacion --binario "$binario" \
    --tecla-lector insert --voz espeak
done
```

Repetir con `BLINDTEXT_CONTROL_RELACION_AUSENTE=1` para
los controles negativos.

Anuncios de los cuatro casos.
