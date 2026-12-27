#!/bin/sh
# Real hablar-foco series for f11.029, alternating variants. Usage: series.sh RONDAS DIRECTORIO.
# This is how series-b was run. series-a ran, in each round and in this order: antes ("--afinidad
# no"), nucleo (""), convoz ("--afinidad con-voz"), giro50 ("--afinidad no --giro-us 50"), giro200
# ("--afinidad no --giro-us 200") and nucleogiro200 ("--giro-us 200"); at that time the default
# slice was zero, so series-a's nucleo is without a slice. In series-b, nucleo ("") was run with the
# default slice of that time, zero.
set -u
rondas=$1
destino=$2
raiz=$HOME/blindtext-worktree-agent-a242f1c7d140c6c2f
mkdir -p "$destino"
cd "$raiz" || exit 2
correr() {
  nombre=$1
  opciones=$2
  intento=1
  while [ "$intento" -le 3 ]; do
    if scripts/pruebas-hablar-foco.sh --eventos 60 --cpu-ocioso 10 --binario target/release/blindtext \
        --salida "$destino/$nombre.txt" --prefijo-atspi "$HOME/.local/opt/blindtext" --opciones "$opciones" \
        > "$destino/$nombre.log" 2>&1; then
      echo "$nombre ok intento $intento"
      return 0
    fi
    intento=$((intento + 1))
  done
  echo "$nombre falló"
}
ronda=1
while [ "$ronda" -le "$rondas" ]; do
  correr "antes-$ronda" "--afinidad no"
  correr "nucleo-$ronda" ""
  correr "nucleoporcion-$ronda" "--porcion-us 100"
  ronda=$((ronda + 1))
done
echo terminado
