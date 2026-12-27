cd ~/blindtext-claude; export BLINDTEXT_FIRST_PCM_SPEED=450
out=~/first-pcm-length; rm -rf $out; mkdir $out
long="Informe de ventas del cuarto trimestre con el detalle por provincia y por sucursal que incluye los pedidos pendientes de entrega los pagos recibidos durante la semana y las observaciones que dejaron los encargados de cada zona para la reunión del lunes con todas las personas del equipo que trabajan en la oficina central y en los depósitos del interior del país donde se preparan los envíos que salen por la tarde"
for c in "name|Guardar" "focus|Guardar botón Guarda los cambios del documento abierto" "long|$long"; do
  BLINDTEXT_FIRST_PCM_PHRASE="${c#*|}" flock -o ~/verificar.cerrojo scripts/audio-null.sh -- python3 scripts/measure-first-pcm.py ~/first_pcm $out/${c%%|*}
  python3 scripts/first_pcm.py $out/${c%%|*}/serie-1.csv $out/${c%%|*}/serie-2.csv > $out/${c%%|*}/summary.json
done
echo TERMINADO
