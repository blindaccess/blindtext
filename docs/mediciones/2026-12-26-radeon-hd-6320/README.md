# The graphics of an old AMD laptop, for the voice

Date: 2026-12-26. Lenovo with an AMD E-450 processor (two cores at 1.65 GHz, without SSE4.1 or AVX)
and its integrated Radeon HD 6320, of the TeraScale 2 generation. Linux Mint 27, Mesa 26.2.4, driver
`radeon`.

## Answer

It is not useful for the reader. Daniela would need some 36 seconds for each second of voice, about
the same as the processor. eSpeak does not use a graphics card and does not need one.

## What the card can use

- Vulkan: no. Mesa only has it for later cards, and what `vulkaninfo` shows is the processor.
- OpenCL: no. Rusticl lists the card only with `RUSTICL_ENABLE=r600`, and `clinfo` then ends with a
  segmentation fault because the driver cannot compile its kernels.
- ROCm and the `amdgpu` driver: no. They start two generations later.
- OpenVINO, the only accelerator of the reader: no. Its plugin for graphics cards is for Intel.
- OpenGL 4.6 with compute shaders: yes, and its results are right. No engine of the reader can speak
  with them.
- Video: it decodes H.264 and VC-1, which has nothing to do with the voice.

## Measured

[bench.c](bench.c), with OpenGL and no window:

- Only multiply-adds: 57 thousand million operations per second.
- The product of a convolution of 256 channels, with its data in memory: 1.3 to 1.5. The memory that
  it shares with the processor is the limit.
- The same product in one core of the processor, with SSE: 0.8.
- Asking for something and having the answer: 0.4 ms on average.

[macs.py](macs.py) reads the decoder of Daniela: 26.5 thousand million multiply-adds for each second
of audio, which are 53 thousand million operations. Even at its unreachable maximum the card would
take almost the whole second.

The shader is a direct one. A better one could be some times faster, and it would still be far from
real time. It has not been tried.

## Run

```sh
gcc -O3 -march=btver1 bench.c -o bench -lEGL -lGL && ./bench
python3 macs.py es_AR-daniela-high.decoder.onnx
```
