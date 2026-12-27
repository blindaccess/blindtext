# Decir todo entre objetos enlazados

El banco usa tres vistas de texto GTK4 en Debian.
Cada una tiene dos líneas. El foco empieza en A y
el atajo existente de Decir todo inicia el comando.
La aplicación declara A → B → C por `FlujoHacia`.
En la segunda corrida también declara C → A.

En ambos recorridos se registraron las seis líneas una
vez y en el mismo orden. El último enlace del
segundo recorrido se descarta antes de volver a A.
No se mueve el foco para leer B o C. Los movimientos
del banco posteriores a la lectura cierran el
diagnóstico y recuperan su bitácora.

El lector solicita el enlace al llegar al final
del texto. Sigue el primer destino válido por orden
publicado y pide texto desde el inicio en ese objeto.
Espera el comienzo de cada línea antes de pedir la
siguiente. El registro de destinos y el tope de 16
saltos acotan el recorrido. Una tecla o un nuevo
foco descarta la lectura en curso.

## Repetición

En Linux, desde la raíz del repositorio y con
`binario` y `salida` en rutas de prueba.

```sh
for ciclo in 0 1; do
  BLINDTEXT_FLUJO_CICLO=$ciclo flock -o "$HOME/verificar.cerrojo" \
    nice -n19 ionice -c3 scripts/medir-texto.sh --salida "$salida-$ciclo" \
    --comando hablar-foco --modo flujo --intervalo-ms 17000 \
    --binario "$binario" --tecla-lector insert --voz espeak
done
```

Anuncios del recorrido lineal y el ciclo.
