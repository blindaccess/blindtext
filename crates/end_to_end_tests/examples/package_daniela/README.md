# Generador offline experimental f12.030

En una copia descartable de 2aa608a, aplicar el parche y compilar en Linux:

```sh
cargo build --locked --release -p pruebas_extremo_a_extremo --example generar_paquete_daniela
./target/release/examples/generar_paquete_daniela /ruta/libonnxruntime.so /ruta/voz /ruta/nueva-privada
```

La carpeta de voz contiene `es_AR-daniela-high.onnx.json` y `transmision/` con encoder y decoder. La salida debe no existir: se crea con permisos 0700, archivos 0600. No copia pesos. Se sintetiza una sola vez cada texto distinto; los alias comparten offset. `audio.f32le` contiene muestras mono IEEE 754 f32 little endian, `indice.tsv` asigna claves a offset y largo en muestras, `manifiesto.txt` registra versión de formato 1, voz, frecuencia y conteos. Se publica mediante rename tras vaciar el archivo temporal. Sin manifiesto la salida es incompleta y debe descartarse. Mantenerla privada.

La cobertura comprende letras españolas en dos cajas, dígitos, todos los signos reconocidos por `nombre_simbolo` en Unicode, roles del protocolo 0..=130 y estados anunciables 0..=43 para esos roles. No cubre texto arbitrario ni garantiza que la carpeta sea compatible con un modelo distinto. La validación del inventario en la revisión fijada dio 3406 claves, 296 textos y 55 signos. No es una prueba acústica.

La síntesis rechaza fallos, PCM vacío, solo ceros o no finito, más de 1.323.000 muestras por frase y plazo de 30 s. El plazo se verifica entre consultas del motor; si una inferencia queda bloqueada, el cierre del trabajador podría esperar. Para un límite externo estricto ejecutar bajo `timeout` del sistema. Una falla deja salida incompleta; elegir otro directorio para repetir. No se ha ejecutado aquí con los modelos reales: hay que comprobar el resultado y su calidad auditiva antes de usarlo.
