# Eco de carácter a 12 pulsaciones por segundo

Se ejecutaron dos series de 12 teclas inyectadas con Mutter en Debian, a
intervalos de 83 ms. BlindText usó eSpeak y eco confirmado, con sesión GNOME
y sumidero PipeWire privados. Se midió desde la inyección de cada tecla hasta
el primer callback con PCM atribuible a su eco.

La mediana de las 24 mediciones fue 13,15 ms, el p95 fue 23,91 ms y el
máximo fue 25,73 ms. Los 22 ecos con tecla siguiente llegaron a tiempo.
Las últimas teclas de las dos series también tuvieron eco. El plazo
observado entre teclas tuvo una mediana de 83,09 ms.

```sh
for serie in 1 2; do
  scripts/medir-externo-foco.sh --sujeto blindtext --escenario eco \
    --eventos 12 --intervalo-teclas-ms 83 --salida "$salida/privado-$serie" \
    --opciones "--eco confirmado --voz espeak"
done
```

Para recalcular el informe desde este directorio:

```sh
python3 -B ../2026-11-23-corte-y-eco-daniela/f12-040-auditar-marcas.py \
  --escenario eco12 privado-1 privado-2
```

- Informe de marcas
- Configuración del banco
