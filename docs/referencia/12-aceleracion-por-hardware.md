# referencia 12: aceleración por hardware

versiones publicadas consultadas el 2026-11-01 en los repositorios oficiales:

- onnx runtime 1.31.1, del 2026-10-26.
- openvino 2026.4.1, del 2026-10-01.
- intel `linux-npu-driver` 1.38.0, del 2026-09-11.
- amd `AMDMIGraphX` `rocm-10.1`, del 2026-10-07.
- nvidia tensorrt 11.4, del 2026-10-09.
- crate `ort` 2.0.0-rc.15, del 2026-10-19.

## onnx runtime como base común

onnx runtime es la biblioteca nativa que ejecuta modelos onnx, y delega en proveedores de ejecución por fabricante. se usa por su api c, sin capas intermedias de python.

proveedores que aplican a linux de 64 bits:

- cpu por defecto: siempre disponible.
- intel oneDNN: `DNNL`, sobre cpu intel.
- xnnpack: cpu optimizada.
- intel openvino: cpu, gpu y npu intel.
- nvidia cuda: gpu nvidia.
- nvidia tensorrt: gpu nvidia con motores optimizados.
- amd migraphx: gpu amd.
- amd vitis ai: npu, ver abajo.
- webgpu: vía dawn y vulkan, independiente del fabricante, a evaluar.

## intel

proveedor openvino:

- dispositivos: `CPU`, `GPU`, `GPU.0`, `GPU.1`, `NPU`, `AUTO`, `HETERO`, `MULTI`.
- el proveedor integrado en el repositorio de onnx runtime está deprecado. la vía recomendada es el plugin aparte.
- la configuración nueva va por `load_config`. `cache_dir`, `precision`, `num_of_threads` y `num_streams` están deprecados.
- propiedades que importan: `CACHE_DIR`, `CACHE_MODE` con `OPTIMIZE_SPEED`, `PERFORMANCE_HINT` con `LATENCY`, `NUM_STREAMS` en 1, `INFERENCE_PRECISION_HINT`, `INFERENCE_NUM_THREADS`.
- precisión: cpu fp32; gpu fp32, fp16 o `ACCURACY`; npu fp16.
- la documentación dice que un solo flujo da menor latencia en tiempo real, y que fp16 rinde cerca del doble en gpu y npu.
- la tabla de compatibilidad de esa página está atrasada, así que hay que verificar pareja de versiones al compilar.

npu intel en linux:

- módulo del kernel `intel_vpu`, desde meteor lake.
- dispositivo `/dev/accel/accel0`.
- espacio de usuario: `linux-npu-driver` más level zero.
- openvino 2026.4 lista soporte de ubuntu 26.04 para npu.
- las npu trabajan mejor con formas fijas. las voces tienen largo variable, así que hay que compilar por tamaños fijos de entrada. esto es hipótesis de diseño hasta medir.

gpu intel: runtime de cómputo con opencl y level zero. el mini pc del usuario tiene i5-1240p con iris xe, sin npu, y sirve como banco de prueba de gpu intel.

api directa: openvino tiene api c propia. se usa solo si la medición muestra ganancia frente a pasar por onnx runtime.

## amd

- el proveedor rocm se eliminó en onnx runtime 1.23.0. la vía vigente es migraphx.
- el paquete `onnxruntime-migraphx` 1.27.1 apunta a linux con glibc 2.34 o superior en x86-64.
- gpu radeon: migraphx sobre rocm.

npu amd en linux: estado confuso, comprobé esto:

- el kernel trae `amdxdna`.
- la página de vitis ai en onnx runtime lista ryzen ai solo para windows.
- la documentación de ryzen ai 1.6 menciona compilación para linux.
- reportes de terceros la hacen funcionar en arch con ryzen ai 1.8.
- un análisis en ryzen ai max lo describe como no listo para producción.

queda como experimental y detrás de medición. no se promete soporte.

## nvidia

- proveedor cuda: bibliotecas propietarias cargadas en tiempo de ejecución.
- proveedor tensorrt y tensorrt rtx: compilan motores optimizados con caché.
- la gpu nvidia discreta se duerme en notebooks. despertarla puede costar más que usar la cpu. por eso se mide el primer audio tras reposo, no solo el promedio.

## formatos de modelo

- onnx: formato principal de intercambio.
- openvino ir, archivos `.xml` y `.bin`: salida compilada para openvino.
- blob de npu y contexto de proveedor: caché de modelo compilado para abrir rápido.
- motor de tensorrt: caché compilada para una gpu dada.
- safetensors o pytorch: solo como origen al convertir, nunca en ejecución.

## cómo se elige el motor: por medición, no por suposición

la intuición dice que la gpu es más rápida, pero para frases muy cortas no siempre es así: despertar la gpu y subir datos puede tardar más que terminar en cpu. supertonic publica números donde una rtx 4090 no siempre gana en textos cortos.

por eso blindtext mide en el equipo real:

- para cada par de voz y dispositivo mide tiempo al primer audio en reposo, tiempo al primer audio en caliente, factor de tiempo real y percentil 99.
- elige el menor percentil 99 de primer audio entre los que superan el tiempo real con margen.
- guarda el resultado y lo repite si cambia el controlador, la voz o el equipo.

orden de prueba: cpu núcleos de rendimiento, gpu integrada, npu, gpu discreta.

## ajustes de cpu que cuentan

- núcleos de rendimiento con afinidad explícita, sin mezclar con núcleos de eficiencia en procesadores híbridos.
- `intra_op` con pocos hilos: para modelos chicos, más hilos no bajan la latencia.
- `session.intra_op.allow_spinning` para evitar dormir hilos durante la inferencia, solo mientras se habla.
- cancelar inferencias con `RunOptions` y terminación, para cortar al instante.
- precarga y una inferencia de calentamiento al arrancar.
- páginas grandes para los pesos y `mlock` para que nunca se vayan a disco.
- avx-512, vnni y amx los aprovecha la propia biblioteca con detección en tiempo de ejecución.
