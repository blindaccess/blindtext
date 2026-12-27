# Eco de carácter inmediato y confirmado, f19.022

Se midió de la llegada de la tecla al primer cuadro audible del eco con
eSpeak, GTK4, GNOME Shell 48.7 y el prefijo PipeWire 1.6.11. La VM usó
Debian 13.8 y cuatro CPU virtuales. El binario de depuración salió del
árbol verificado en Linux.

## Resultado a 12 teclas por segundo

- Inmediato. Medianas de p50, p95 y p99 de 15,0, 24,4 y 25,9 ms. Peor
  p95 de 25,3 ms. Cero ecos tardíos de 72.
- Confirmado. Medianas de p50, p95 y p99 de 14,7, 25,2 y 25,6 ms. Peor
  p95 de 25,4 ms. Cero ecos tardíos de 72.
- En cada una de las seis series hubo 24 causas completas de 24.
  El objetivo de f01.036 pide que cada eco llegue antes de la tecla
  siguiente. El intervalo configurado fue de 83 ms.
- El alcance de la comparación es la VM con el foco fijo en una entrada
  GTK4. Queda la medición de audio en hardware físico de f01.033.

Resultados y percentiles ·
Filas de las seis series ·
Limpieza.

## Diagnóstico del arranque

El control con Xwayland completó el modo inmediato. El intento siguiente
agotó el plazo en las tres llamadas D-Bus `CreateSession` de Mutter. El
lector todavía no había arrancado. En la variante con `--no-x11` se
completaron las tres rondas alternadas, con idéntico escenario y tamaño
de serie. El ensayo aísla una configuración que permite la medición.
La causa interna del bloqueo de Mutter sigue abierta.

Registro del control ·
[Guion del ensayo](medir-f19022.sh).

## Reproducción en Debian

Desde el árbol verificado, compilá y ejecutá la medición bajo el cerrojo.
El guion del repositorio inicia GNOME con `--no-x11` y guarda los registros
del compositor y del teclado si falla el arranque.

```sh
salida=$(mktemp -d)
flock -o "$HOME/verificar.cerrojo" bash -s -- "$salida" <<'SH'
set -eu
trap 'scripts/limpiar.sh --detalle' EXIT
cargo build -p arranque
scripts/pruebas-eco.sh --series 3 --teclas 24 --directorio "$1"
SH
```

Los archivos `wayland/*.txt` guardan las marcas crudas para
`blindtext diagnostico latencia ARCHIVO`.

## Repetición con el guion del repositorio

Debian aprobó las ocho compuertas con el cambio de GNOME del guion y el
soporte de subrayado y tachado. La repetición volvió a completar los 72
ecos de cada modo, con cero tardíos. Los p50, p95 y p99 medianos fueron
14,7, 25,3 y 25,8 ms en inmediato, y 15,1, 24,9 y 25,7 ms en confirmado.

Repetición ·
Filas por serie ·
Compuerta Linux.
