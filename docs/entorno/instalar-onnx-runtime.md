# Preparar ONNX Runtime 1.31.1 para Debian 13

Descargá la rueda oficial de CPU que corresponda al Debian donde va a correr Blindtext y
conservá el nombre original. [Metadatos oficiales de PyPI 1.31.1](https://pypi.org/pypi/onnxruntime/1.31.1/json).

- Debian amd64 (x86_64), 23 760 717 bytes, SHA-256
  `74a6a52994616c4d18b33db1e13c226333a70a6ba07480a5cab9c2a50dff1430`.
  [Rueda x86_64](https://files.pythonhosted.org/packages/fc/0a/c887bcb84a9455b2723825381a77af38611a80f996f804e20fde5f671b63/onnxruntime-1.31.1-cp313-cp313-manylinux_2_28_x86_64.whl).
- Debian arm64 (aarch64), 21 420 628 bytes, SHA-256
  `dcaedc50333876f3829ab966b242147f0e548229e29c36fe44622ecf748c25ee`.
  [Rueda aarch64](https://files.pythonhosted.org/packages/e1/e1/633d4994db0620d31f34d9962119bc4ebd0b2ef4c9a030f91c7843fb9672/onnxruntime-1.31.1-cp313-cp313-manylinux_2_28_aarch64.whl).

Desde la raíz del repositorio, ejecutá con tu usuario habitual. `RUTA_WHEEL` es la rueda
descargada y `DESTINO_EXPLICITO` es un directorio nuevo cuyo padre ya existe y es de
confianza.

```sh
python3 -BEs scripts/extract-onnx-runtime.py RUTA_WHEEL DESTINO_EXPLICITO
```

Este comando usa solo la biblioteca estándar de Python durante la preparación, sin acceso
a red ni instalación con pip. Funciona con una rueda de cualquiera de las dos arquitecturas,
incluso desde otra máquina. Verifica el nombre, tamaño y SHA-256 antes de abrir el ZIP.
Publica juntas `libonnxruntime.so.1.31.1`, `libonnxruntime_providers_shared.so`, `LICENSE`,
`ThirdPartyNotices.txt` y `Privacy.md`. Usa un renombrado exclusivo y conserva cualquier
destino previo. El sistema de archivos de destino debe admitir `renameat2` en Linux.

Para una sonda Rust que reciba la biblioteca, pasá la ruta absoluta a
`libonnxruntime.so.1.31.1` dentro del directorio publicado. El proceso que carga ONNX Runtime
requiere `ORT_DISABLE_TELEMETRY=1` y usa la biblioteca nativa directamente.
Contrato de carga y sondas.

## Prueba local sin red

```sh
python3 -BEs scripts/extract-onnx-runtime-tests.py
```

La prueba usa ruedas sintéticas para verificar la selección de archivos, el rechazo de
entradas inválidas, la limpieza temporal y la conservación de un destino previo o concurrente.

## Evidencia del 22 de noviembre de 2026

Se extrajeron las dos ruedas oficiales con este comando y se comprobó la arquitectura de
cada ELF. La biblioteca principal declara `libonnxruntime.so.1` como SONAME y usa la libc
y la biblioteca estándar C++ de Debian. SHA-256 de los ELF extraídos:

- aarch64 — `8aa3b76b28c778a2b1dd660d34161adb1d508c9ccd04ff9dc80e26eca5df8467`.
- x86_64 — `fc44112fbe06d7d689c57e11d3862031f64711007e4ee020f8eed5185fd2c1d3`.

Pasaron las diez pruebas del extractor, las siete del divisor de Daniela y la regresión
de descarga. Quedan la publicación con `renameat2` y la carga de los ELF en Debian.
