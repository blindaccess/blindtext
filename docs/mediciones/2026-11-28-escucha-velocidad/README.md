# Escucha de Daniela y eSpeak a velocidad alta

Se prepararon seis pares con las tres frases del banco
de velocidad. Daniela salió del decodificador a 3× y
se ajustó en duración con Rubber Band. eSpeak NG
1.52.0 usó `es-419` a 350 y 450 palabras por minuto.

Se compara el tramo desde la primera hasta la última
ventana de 5 ms con RMS de al menos −40 dBFS. La
diferencia por par quedó dentro de 5 %. Las muestras
de cada par tienen la misma duración total, con
rampas de 3 ms y un nivel RMS común. El guion
aleatoriza el orden de las frases y la letra de cada
motor. Los audios y la clave se guardan fuera de Git.

Para repetir, copiar junto a `preparar-escucha.py` el
[guion de compresión](../2026-11-28-velocidad-daniela/medir-compresion.py).
Usar las capturas del [decodificador por tramos](../2026-11-28-duracion-daniela/README.md#llegada-de-los-tramos).
En Debian, con la voz eSpeak y Rubber Band instalados,
pasar un directorio nuevo de salida y una ruta nueva
para la clave.

```sh
python3 -B preparar-escucha.py "$capturas" "$salida" "$clave"
```

Se registra una preferencia A, B o empate por par y
cualquier palabra que cueste entender. El resultado
no se usó todavía para recomendar un umbral.

Instrucciones · Duraciones.
