#!/bin/sh
# Battery of despertar_park for f11.029. Usage: banco.sh SALIDA
set -u
cd "$HOME/blindtext-worktree-agent-a242f1c7d140c6c2f" || exit 2
B=target/release/examples/despertar_park
R="--repeticiones 5000"
{
  echo "# carga al empezar: $(cat /proc/loadavg)"
  echo "## base, cpus libres, tres corridas"
  for i in 1 2 3; do $B $R; done
  echo "## misma cpu (3/3), tres corridas"
  for i in 1 2 3; do $B $R --cpus 3 3; done
  echo "## cpus distintas fijas"
  $B $R --cpus 2 3
  $B $R --cpus 1 2
  echo "## misma cpu con el despertador ocupado 300 us tras el unpark"
  $B $R --cpus 3 3 --trabajo-us 300
  echo "## cpus libres con el despertador ocupado 300 us"
  $B $R --trabajo-us 300
  echo "## costo según cuánto lleva ociosa la cpu (pausa del despertador), cpus libres"
  for p in "0 100" "100 200" "200 400" "400 800" "2000 5000"; do $B $R --pausa $p; done
  echo "## misma cpu con pausa larga"
  $B $R --cpus 3 3 --pausa 2000 5000
  echo "## giro, pausa 200-2000"
  for g in 50 200 1000; do $B $R --giro-us $g; done
  echo "## giro, pausa 50-300 (actividad reciente)"
  for g in 50 200; do $B $R --giro-us $g --pausa 50 300; done
  echo "## misma cpu con otro hilo girando en ella (ocupante), sin y con porción propia de 100 us"
  $B $R --cpus 3 3 --ocupante
  $B $R --cpus 3 3 --ocupante --porcion-us 100
  $B $R --cpus 3 3 --porcion-us 100
  echo "## SCHED_FIFO 10 (con sudo, solo para medir: sin privilegios RLIMIT_RTPRIO es 0)"
  sudo -n chrt -f 10 $B $R
  echo "# carga al terminar: $(cat /proc/loadavg)"
} > "$1" 2>&1
