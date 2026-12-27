# f13: aceleración por hardware

objetivo: usar el acelerador de menor latencia que tenga cada equipo, comprobado por medición.

crates: `infraestructura_aceleracion`, `ffi_openvino`.

depende de: f12.

terminado cuando: al instalar una voz, blindtext mide el equipo, elige dispositivo y guarda el perfil. cada fabricante con hardware disponible tiene su resultado documentado.

cantidad de puntos: 37.

## puntos

- f13.001: detectar cpu: avx2, avx-512, vnni, amx, núcleos de rendimiento y de eficiencia.
- f13.002: detectar gpu por `/sys/class/drm`.
- f13.003: detectar aceleradores por `/sys/class/accel`.
- f13.004: detectar módulos `intel_vpu`, `amdxdna` y `nvidia`.
- f13.005: detectar bibliotecas disponibles con `dlopen`, sin enlazarlas.
- f13.006: definir el formato de `perfil_hardware.toml`.
- f13.007: escribir el banco de selección: primer audio en reposo, en caliente, factor de tiempo real y percentil 99.
- f13.008: incluir el costo de despertar el dispositivo tras 10 segundos sin uso.
- f13.009: elegir ganador según la decisión d12.
- f13.010: repetir la medición al cambiar controlador, voz o equipo.
- f13.011: permitir forzar un dispositivo por configuración.
- f13.012: caer a cpu ante cualquier falla del acelerador.
- f13.013: probar oneDNN en cpu intel.
- f13.014: probar xnnpack en cpu.
- f13.015: instalar el plugin de openvino recomendado y comprobar la pareja de versiones.
- f13.016: configurar openvino con `load_config`, sin las opciones deprecadas.
- f13.017: usar `PERFORMANCE_HINT` en `LATENCY`.
- f13.018: usar `NUM_STREAMS` en 1.
- f13.019: usar `CACHE_DIR` con `OPTIMIZE_SPEED`.
- f13.020: medir gpu iris xe del mini pc con precisión fp16.
- f13.021: medir cpu i5-1240p con núcleos de rendimiento.
- f13.022: probar la npu intel en un equipo meteor lake o más nuevo, con `linux-npu-driver`.
- f13.023: resolver formas fijas para npu con recipientes de largo.
- f13.024: evaluar la api c directa de openvino si la capa de onnx runtime cuesta.
- f13.025: probar migraphx en gpu radeon.
- f13.026: probar npu amd con `amdxdna`, marcada experimental.
- f13.027: documentar el estado real de la npu amd en linux tras probar.
- f13.028: probar cuda en gpu nvidia.
- f13.029: probar tensorrt con caché de motor.
- f13.030: medir el despertar de gpu discreta en notebook.
- f13.031: probar webgpu sobre vulkan como opción sin fabricante.
- f13.032: probar en aarch64 con cpu.
- f13.033: guardar modelos compilados en caché para abrir rápido.
- f13.034: medir el arranque en frío con caché y sin caché.
- f13.035: controlar que el acelerador no se duerma entre frases si eso mejora el percentil 99.
- f13.036: publicar los resultados en `docs/mediciones/`.
- f13.037: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
