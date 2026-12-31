"""As root: a keyboard with wheels and a volume axis, or a program that keeps every keyboard.

Usage: fake-keyboard.py wheels | libinput | hold SECONDS
"""

import ctypes
import fcntl
import os
import struct
import sys
import time
from pathlib import Path
from typing import Any

EV_SYN, EV_KEY, EV_REL, EV_ABS = 0, 1, 2, 3
WHEEL, HWHEEL, WHEEL_HI, HWHEEL_HI, VOLUME, KEY_K = 8, 6, 11, 12, 0x20, 37
EVIOCGRAB = 0x40044590


def request(number: int, size: int = 4) -> int:
    return 1 << 30 | size << 16 | ord("U") << 8 | number


# Create the keyboard as the driver of a wireless receiver does.
def create() -> int:
    device = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    for kind in (EV_KEY, EV_REL, EV_ABS):
        fcntl.ioctl(device, request(100), kind)
    for code in range(1, 120):
        fcntl.ioctl(device, request(101), code)
    for code in (WHEEL, HWHEEL, WHEEL_HI, HWHEEL_HI):
        fcntl.ioctl(device, request(102), code)
    fcntl.ioctl(device, request(103), VOLUME)
    # struct uinput_abs_setup: the code and its input_absinfo
    fcntl.ioctl(device, request(4, 28), struct.pack("=Hxx6i", VOLUME, 0, 0, 100, 0, 0, 0))
    name = b"Wireless keyboard".ljust(80, b"\0")
    fcntl.ioctl(
        device,
        request(3, 92),
        struct.pack("=4H", 3, 0x46D, 0xC52B, 1) + name + struct.pack("=I", 0),
    )
    fcntl.ioctl(device, ord("U") << 8 | 1)
    return device


def send(device: int, *events: tuple[int, int, int]) -> None:
    for kind, code, value in (*events, (EV_SYN, 0, 0)):
        os.write(device, struct.pack("=qqHHi", 0, 0, kind, code, value))


# Find the device of the reader by its name.
def reader_keyboard() -> str:
    for path in map(str, Path("/sys/class/input").glob("event*/device/name")):
        if Path(path).read_text(encoding="utf-8").strip() == "BlindText keyboard":
            return "/dev/input/" + path.split("/")[4]
    raise SystemExit("the reader has no keyboard")


def wheels() -> None:
    output = os.open(reader_keyboard(), os.O_RDONLY | os.O_NONBLOCK)
    device = create()
    time.sleep(3)
    send(device, (EV_KEY, KEY_K, 1))
    send(device, (EV_KEY, KEY_K, 0))
    send(device, (EV_REL, WHEEL, 1), (EV_REL, WHEEL_HI, 120))
    send(device, (EV_REL, HWHEEL, -1), (EV_REL, HWHEEL_HI, -120))
    send(device, (EV_ABS, VOLUME, 50))
    time.sleep(1)
    data = os.read(output, 24 * 64)
    for offset in range(0, len(data), 24):
        _, _, kind, code, value = struct.unpack("=qqHHi", data[offset : offset + 24])
        if kind != EV_SYN:
            print(f"got type={kind} code={code} value={value}", flush=True)


# Tell what a desktop learns from the volume axis: libinput reads the devices for all of them.
def libinput() -> None:
    device = create()
    time.sleep(1)
    path = next(
        "/dev/input/" + name.split("/")[4]
        for name in map(str, Path("/sys/class/input").glob("event*/device/name"))
        if Path(name).read_text(encoding="utf-8").strip() == "Wireless keyboard"
    )
    # libinput opens and closes the devices with these two functions, which must stay alive.
    opener = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_void_p)(
        lambda name, flags, _data: os.open(name, flags)
    )
    closer = ctypes.CFUNCTYPE(None, ctypes.c_int, ctypes.c_void_p)(
        lambda file, _data: os.close(file)
    )
    addresses = [ctypes.cast(function, ctypes.c_void_p).value for function in (opener, closer)]
    interface = (ctypes.c_void_p * 2)(*addresses)
    library = ctypes.CDLL("libinput.so.10")
    for name in ("libinput_path_create_context", "libinput_path_add_device", "libinput_get_event"):
        getattr(library, name).restype = ctypes.c_void_p
    context = ctypes.c_void_p(library.libinput_path_create_context(interface, None))
    if not library.libinput_path_add_device(context, path.encode()):
        raise SystemExit("libinput refused the keyboard")

    # Give the types of the events that came: 300 is a key and 404 a wheel.
    def received() -> list[Any]:
        time.sleep(0.3)
        library.libinput_dispatch(context)
        types = []
        while event := library.libinput_get_event(context):
            types.append(library.libinput_event_get_type(ctypes.c_void_p(event)))
            library.libinput_event_destroy(ctypes.c_void_p(event))
        return types

    received()
    for name, events in (
        ("volume", ((EV_ABS, VOLUME, 50),)),
        ("key", ((EV_KEY, KEY_K, 1),)),
        ("wheel", ((EV_REL, WHEEL, 1), (EV_REL, WHEEL_HI, 120))),
    ):
        send(device, *events)
        print(f"libinput after {name}: {received()}", flush=True)


# Capture every device before the reader does.
def hold(seconds: float) -> None:
    held = []
    for path in map(str, Path("/dev/input").glob("event*")):
        device = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
        try:
            fcntl.ioctl(device, EVIOCGRAB, 1)
            held.append(path)
        except OSError as error:
            print(path, error)
    print("held", len(held), flush=True)
    time.sleep(seconds)


if sys.argv[1] in ("wheels", "libinput"):
    globals()[sys.argv[1]]()
else:
    hold(float(sys.argv[2]))
