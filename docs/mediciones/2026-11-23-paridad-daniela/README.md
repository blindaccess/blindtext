# Paridad de Daniela High con su grafo original

Se cotejó el PCM f32 del modelo original con el del codificador y decodificador
partidos. Ambos recibieron los mismos identificadores de la configuración oficial
y los mismos valores `[0, 1, 0]` para ruido, duración y ruido de duración. La sonda
ejecuta el decodificador completo. Una prueba negativa cambia un bit de una
muestra para verificar que el comparador detecta la diferencia.

| Fonemas | IDs | Cuadros latentes | Muestras idénticas |
| --- | ---: | ---: | ---: |
| `ˈaɾ` | 9 | 29 | 7424 |
| `ˈaɾ ˈaɾ ˈaɾ ˈaɾ` | 33 | 48 | 12288 |
| `ˈola mˈundo.` | 27 | 56 | 14336 |

Los tres casos dieron error máximo y RMSE de cero. Se reprodujo en dos procesos
independientes y otra vez con la sonda del repositorio. El ensayo fue en Mac ARM64
con ONNX Runtime 1.31.1 y Rust 1.100.0.
IDs, formas y métricas.

```sh
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example comparar_daniela_original -- "$biblioteca_absoluta" "$json" \
  "$onnx_original" "$codificador" "$decodificador"
```

Los SHA-256 del codificador y el decodificador partidos fueron
`84db6e08a2b5c7f37f7816e1ca01462c25d00c2e9bf2beef97e4d4bf58a94468` y
`66d1d491a2539911c4ba7fef1c68a8acb58d185e88f2d69481a44d49b397c87a`.
[Origen del modelo y de la configuración](../../entorno/instalar-daniela.md).
[ONNX Runtime de referencia](../2026-11-22-banco-piper/README.md).

## Referencia libpiper con una oración de texto

Se compiló el código oficial de libpiper 1.8.0 en Mac ARM64 con las cabeceras
ONNX Runtime 1.22.0 que espera el código, la biblioteca 1.31.1 y eSpeak NG 1.52.0.1
de la rueda oficial Piper 1.4.2. La traza confirma los enlaces cargados.
[Fuentes de libpiper 1.8.0](https://github.com/OHF-Voice/piper1-gpl/tree/v1.8.0/libpiper).
Enlaces observados.

Para «Hola, mundo.» se obtuvieron los mismos fonemas en NFD y 29 IDs. Todos
los recorridos usaron 54 cuadros y 13.824 muestras a 22.050 Hz, con ruido cero.
El último fragmento de libpiper conserva muestras aun cuando devuelve
`PIPER_DONE`. La comparación incluyó esas muestras.
Entrada exacta.

- Con ONNX Runtime en optimización básica y un hilo, el grafo original y el
  partido completo coincidieron bit a bit con libpiper.
- Con optimización completa y dos hilos, los dos grafos siguieron coincidiendo
  entre sí. Frente a libpiper, el máximo absoluto fue 1,394 × 10⁻⁶ y el
  RMSE 1,305 × 10⁻⁷. Cambiar solo los hilos o solo la optimización también
  cambió muestras.
- El flujo de Blindtext produjo 14 tramos contiguos con margen 16. Frente a
  libpiper, el máximo absoluto fue 2,129 × 10⁻⁶ y el RMSE 1,621 × 10⁻⁷.
  Frente al decodificador completo de Blindtext, fueron 7,823 × 10⁻⁷ y
  5,314 × 10⁻⁸.

Las dos ejecuciones de cada ruta reprodujeron sus bytes. El audio pendiente se
simuló para medir el flujo. Quedan la repetición en Debian y la evaluación de
escucha. La fuente de la sonda y el procedimiento están en
`/private/tmp/blindtext-oraculo-daniela.Gf6TGa3C/libpiper-lab/REPRODUCIR.txt`.
Comparaciones completas.
