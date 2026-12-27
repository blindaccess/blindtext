"""Measure key to first voice sample on the sink monitor of the live session."""
import array, atexit, fcntl, os, signal, struct, subprocess, sys, threading, time
UI = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
fcntl.ioctl(UI, 0x40045564, 1)
for key in range(1, 128): fcntl.ioctl(UI, 0x40045565, key)
os.write(UI, struct.pack("80sHHHHi", b"blindtext-check", 3, 1, 1, 1, 0) + bytes(1024)); fcntl.ioctl(UI, 0x5501)
os.initgroups("user", 1000); os.setgid(1000); os.setuid(1000)
os.environ.update(XDG_RUNTIME_DIR="/run/user/1000", DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/1000/bus", HOME="/home/user", WAYLAND_DISPLAY="wayland-0", LANG="es_AR.UTF-8")
children = []; atexit.register(lambda: [c.kill() for c in children]); signal.signal(signal.SIGTERM, lambda *_: sys.exit(4))
def emit(code, value):
    for kind, c, v in ((1, code, value), (0, 0, 0)): os.write(UI, struct.pack("llHHi", 0, 0, kind, c, v))
def tap(code):
    at = time.monotonic(); emit(code, 1); time.sleep(0.02); emit(code, 0); return at
record = subprocess.Popen(["pw-cat","--record","--raw","--target","alsa_output.pci-0000_00_1b.0.analog-stereo","-P","stream.capture.sink=true",
    "--latency","256","--format","f32","--rate","48000","--channels","2","-"], stdout=subprocess.PIPE, bufsize=0); children.append(record)
sound = []; lock = threading.Lock()
def listen():
    while True:
        raw = record.stdout.read(256 * 8); now = time.monotonic()
        if not raw: return
        loud = [i // 2 for i, v in enumerate(array.array("f", raw[:len(raw) // 8 * 8])) if abs(v) > 0.002]
        if loud:
            size = len(raw) // 8
            with lock: sound.append((now - (size - loud[0]) / 48000, now - (size - loud[-1]) / 48000))
threading.Thread(target=listen, daemon=True).start()
def last():
    with lock: return sound[-1][1] if sound else 0
def quiet(span=0.25, limit=8):
    end = time.monotonic() + limit
    while time.monotonic() < end and time.monotonic() - last() < span: time.sleep(0.01)
def first_after(at, limit=1.5):
    while time.monotonic() - at < limit:
        with lock: found = next((s[0] for s in sound if s[0] > at), None)
        if found: return found
        time.sleep(0.002)
ACTIVE = """import gi; gi.require_version("Atspi","2.0")
from gi.repository import Atspi
d=Atspi.get_desktop(0)
for i in range(d.get_child_count()):
    a=d.get_child_at_index(i)
    for j in range(a.get_child_count() if a else 0):
        w=a.get_child_at_index(j)
        if w and w.get_state_set().contains(Atspi.StateType.ACTIVE): print(w.get_name())"""
def focused(): return "Medición de BlindText" in subprocess.run([sys.executable, "-I", "-c", ACTIVE], capture_output=True, text=True).stdout
def show(name, v, missed):
    v.sort(); pick = lambda q: v[min(len(v) - 1, int(q * len(v)))] * 1000
    print(name, "n", len(v), "sin senal", missed, *(["p50 %.1f p95 %.1f p99 %.1f max %.1f ms" % (pick(.5), pick(.95), pick(.99), v[-1] * 1000)] if v else []), flush=True)
time.sleep(2)
for scene, count in [(a.split("=")[0], int(a.split("=")[1])) for a in sys.argv[1:]]:
    app = subprocess.Popen([sys.executable, "-I", "/tmp/app.py", scene]); children.append(app); time.sleep(2.5)
    for attempt in range(4):
        if focused(): break
        if attempt % 2 == 0: tap(1)
        else: emit(56, 1); tap(15); emit(56, 0)
        time.sleep(1.5)
    if not focused(): print(scene, "la ventana no tiene el foco; no mando teclas"); app.kill(); continue
    quiet(); values, missed = [], 0
    for n in range(count):
        with lock: sound.clear()
        if scene == "lista": at = tap(108 if (n // 30) % 2 == 0 else 103)
        elif scene == "eco": at = tap((30, 48, 18, 32, 23, 24, 50, 19)[n % 8])
        else:
            tap(15); time.sleep(1.2); at = time.monotonic(); emit(29, 1); time.sleep(0.02); emit(29, 0); time.sleep(0.5)
            with lock: ends = [s[1] for s in sound]
            if ends and ends[-1] > at: values.append(ends[-1] - at)
            else: missed += 1
            quiet(); continue
        found = first_after(at)
        if found: values.append(found - at)
        else: missed += 1
        if scene == "lista": time.sleep(0.15); tap(29)
        quiet(0.12 if scene == "eco" else 0.25)
    show(scene, values, missed); app.kill(); time.sleep(0.8)
