# ONNX Runtime 1.31.1 y espera activa después de Run

Prueba C17 privada en Mac ARM64 con la biblioteca CPU del wheel oficial, ABI 31 y
compilación `6af1a93`. `sonda_spinning.c` comprueba todos los elementos de la salida
de un MatMul f32 de 512×512, con dos hilos intra-op incluyendo al llamador, ejecución
secuencial, un hilo inter-op y un proceso por modo. Cada serie descarta una inferencia
de calentamiento y registra 12 por modo. La segunda invierte el orden de los procesos.

Los CSV incluyen pared y CPU durante `Run`, CPU del proceso durante los primeros
20 ms aproximados después de `Run` y durante los aproximadamente 180 ms siguientes.
Las ventanas usan `nanosleep` y el consumo usa `getrusage` de usuario más sistema.
La comprobación de matrices ocurre después de las dos ventanas.

Las medianas de CPU de la primera ventana se expresan en microsegundos para ambas series.

- Global por defecto, 16.102 y 14.984.
- Global con `SetGlobalSpinControl(1)`, 14.792,5 y 15.240.
- Global con spinning y clave de sesión `session.intra_op.allow_spinning=0`, 15.000 y 15.614.
- Global con spinning y clave de sesión `session.force_spinning_stop=1`, 15.381,5 y 15.017.
- Global con `SetGlobalSpinControl(0)`, 13,5 y 13,5.
- Dedicado con spinning, 15.251,5 y 14.921,5.
- Dedicado con spinning y `session.force_spinning_stop=1`, 18 y 7.

La segunda ventana tuvo medianas de 7,5 a 19 µs en todos los modos. La espera
activa observada con este binario y esta carga fue transitoria. El MatMul detecta
el efecto sobre la CPU posinferencia. Las latencias de Run variaron entre las
series y la prueba no mide PCM.

## Reproducción

Los tres encabezados oficiales deben estar en `cabeceras` y la biblioteca oficial en
`biblioteca`. El SHA-256 de la biblioteca usada es
`f8b06155feece624e55e49124340eea279da812529ae6fbc46a9f2be9c9cad2e`.

```sh
python3 generar_matmul.py 512 matmul.onnx
mkdir target
ln -s "$biblioteca" target/libonnxruntime.1.dylib
cc -std=c17 -O2 -Wall -Wextra -Werror -pedantic -I "$cabeceras" \
  sonda_spinning.c target/libonnxruntime.1.dylib -Wl,-rpath,@executable_path -o target/sonda
for modo in global-default global-spin global-clave-no-spin global-force global-no-spin dedicado-spin dedicado-force; do
  ORT_DISABLE_TELEMETRY=1 target/sonda "$modo" matmul.onnx
done
```

Guardar las seis columnas con la cabecera de los CSV. Para reproducir la segunda
serie, ejecutar otra vez con la lista de modos invertida. Retirar `target/sonda` y
el enlace temporal al terminar.

El control global se fija antes de crear el pool. En esta prueba, las dos opciones
de sesión conservaron la espera observada del pool global. En el pool dedicado,
`session.force_spinning_stop=1` redujo el trabajo al salir de cada `Run`. Una frase
puede ejecutar varios `Run`. El ensayo dedicado cambia la topología y queda como
comparación aparte.
[Implementación del pool 1.31.1](https://github.com/microsoft/onnxruntime/blob/v1.31.1/onnxruntime/core/util/thread_utils.cc#L239-L249).
[Opciones de sesión 1.31.1](https://cdn.jsdelivr.net/gh/microsoft/onnxruntime@v1.31.1/include/onnxruntime/core/session/onnxruntime_session_options_config_keys.h).

## Ensayo con Daniela High

Cuatro procesos en orden predeterminado, desactivada, desactivada, predeterminado.
Cada proceso usó el pool global de dos hilos, ONNX, primer tramo 2, piso 16,
techo 64, margen 16 y dos repeticiones por largo después de la pasada descartada.
Un JSON temporal fijó `inference.noise_scale` e `inference.noise_w` en 0 para ambos
modos. Las muestras de cada largo coincidieron en toda la serie.

| Espera activa | Primer PCM corto, medio y largo (mediana, ms) | Factor de tiempo real corto, medio y largo (mediana) |
| --- | ---: | ---: |
| Predeterminada | 50,36 / 52,77 / 68,49 | 0,60 / 0,69 / 0,50 |
| Desactivada | 51,98 / 54,13 / 76,90 | 0,62 / 0,74 / 0,52 |

Se midió en Mac ARM64 y el receptor fue en memoria. En la muestra más lenta
del perfil medio sin espera activa el factor de tiempo real fue 1,05. Faltan
series nativas de Debian con más repeticiones y una medición de CPU posfrase
con Daniela. El control agregado al banco permite repetir ambas configuraciones
con los mismos modelos. La espera se mantiene desactivada durante todo el
proceso que corre con la opción.
Las 24 observaciones.
[Grafos y pesos de referencia](../2026-11-22-banco-piper/hilos-y-formato.md).

```sh
ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
  --example banco_piper -- "$biblioteca_absoluta" "$json_sin_ruido" \
  "$codificador_onnx" "$decodificador_onnx" 2 --perfil 2,2,16,64,16 --sin-espera-activa
```

Para repetir la configuración predeterminada, omitir la última opción.
