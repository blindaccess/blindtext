"""Find the OpenVINO devices that this machine could use for Daniela."""

import re
from collections.abc import Iterator
from pathlib import Path
from typing import Any

INTEL = "0x8086"
# Intel graphics inside the processor always have this PCI address.
INTEGRATED_ADDRESS = "0000:00:02.0"
DRIVER_LIBRARIES = (
    Path("/usr/lib/x86_64-linux-gnu/libze_intel_gpu.so.1"),
    Path("/usr/lib/x86_64-linux-gnu/libze_intel_npu.so.1"),
)
PREFERENCES = {"openvino-cpu": "cpu", "openvino-gpu": "gpu", "openvino-npu": "npu"}

# The kinds of device that each reserved name can be in a profile.
KINDS = {
    "openvino-cpu": ("cpu",),
    "openvino-gpu": ("integrated-gpu", "discrete-gpu"),
    "openvino-npu": ("npu",),
}


# List the Intel devices behind one class of kernel nodes.
def intel_devices(system: Path, pattern: str) -> Iterator[Any]:
    for node in sorted((system / "class").glob(pattern)):
        vendor = node / "device/vendor"
        if vendor.is_file() and vendor.read_text(encoding="ascii").strip() == INTEL:
            yield (node / "device").resolve().name


# Name the versions of the user-space drivers without recording their paths.
def driver_identity(preference: str, libraries: tuple[Path, ...]) -> str:
    versions = [library.resolve().name for library in libraries if library.exists()]
    return re.sub(r"[^A-Za-z0-9._-]", "_", "-".join([preference, *versions]))[:96]


# Return the preference name, the profile's kind of device and the driver of each candidate.
def openvino_devices(
    system: Path = Path("/sys"), libraries: tuple[Path, ...] = DRIVER_LIBRARIES
) -> list[tuple[Any, Any, Any]]:
    found = [("openvino-cpu", "cpu")]
    graphics = list(intel_devices(system, "drm/renderD*"))
    if graphics:
        integrated = INTEGRATED_ADDRESS in graphics
        found.append(("openvino-gpu", "integrated-gpu" if integrated else "discrete-gpu"))
    if any(intel_devices(system, "accel/accel*")):
        found.append(("openvino-npu", "npu"))
    return [(name, device, driver_identity(name, libraries)) for name, device in found]
