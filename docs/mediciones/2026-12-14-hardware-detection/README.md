# Hardware detection (f13.001 to f13.005)

`infrastructure_acceleration` now reads the hardware inventory that
the selection bench will start from. Every reader takes a root
directory, so the unit tests run on fake `/proc` and `/sys` trees.

- **Processor (`cpu.rs`, f13.001).** It reads the flags of
  `/proc/cpuinfo`:
  - AVX2 from `avx2`;
  - AVX-512 from `avx512f`;
  - VNNI from `avx512_vnni` or `avx_vnni`;
  - AMX from `amx_tile`.

  On hybrid Intel processors it counts the CPUs listed in
  `/sys/devices/cpu_core/cpus` and `/sys/devices/cpu_atom/cpus`.
  Without them, every logical CPU counts as a performance CPU.
- **Graphics cards (`pci_devices.rs`, f13.002).** It reads the
  `cardN` nodes of `/sys/class/drm` with their PCI vendor, device and
  bound driver. It skips the connectors (`card0-HDMI-A-1`) and the
  render nodes.
- **Accelerators (`pci_devices.rs`, f13.003).** It reads the
  `accelN` nodes of `/sys/class/accel` in the same way.
- **Kernel modules (`kernel_modules.rs`, f13.004).** It checks
  `/sys/module/intel_vpu`, `amdxdna` and `nvidia`.
- **Runtimes (`libraries.rs`, f13.005).** It asks the dynamic loader
  for ONNX Runtime, OpenVINO, Level Zero, OpenCL, CUDA and HIP. The
  probe is `ffi_linux::shared_library_available`, which calls
  `dlopen` with `RTLD_LAZY | RTLD_LOCAL` and closes the handle at
  once. Nothing is linked. Loading runs the library's constructors,
  so the probe belongs at setup only.

## Checks

- Unit tests:
  - a hybrid processor with 8 performance and 9 efficiency CPUs;
  - a server processor with every instruction set;
  - a missing `cpuinfo`;
  - two cards with a connector and a render node beside them;
  - an AMD accelerator without a driver, and a missing accelerator
    class;
  - one loaded module among unrelated ones;
  - a runtime found under its second library name;
  - `dlopen` of `libc.so.6` and of a missing library.
- `tests/real_machine.rs` prints the inventory of the machine that
  runs it.

## Real machines

- VM 201 (Debian 13, virtual CPU):
  - AVX2 and VNNI, 8 performance CPUs, not hybrid;
  - no card, no accelerator, no module;
  - OpenCL found.

  Output.
- The Proxmox host, an i5-1240P, ran the same test binary, which
  only reads files:
  - AVX2 and VNNI;
  - 8 performance and 8 efficiency CPUs, matching `cpu_core` 0-7 and
    `cpu_atom` 8-15;
  - `card0` reported as Intel `0x46a6` (Iris Xe) on `i915`, with the
    five connectors skipped;
  - no NPU, no module;
  - OpenCL found.

  Output.

No machine at hand has an NPU, a discrete GPU or AMX. Those paths are
covered by the fake trees only. The profile file, the selection bench
and the device choice are `f13.006` onwards.
